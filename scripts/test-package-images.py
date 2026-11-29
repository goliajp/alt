#!/usr/bin/env python3
"""The identity of the images of a server bundle: what an archive is held to."""

import copy
import hashlib
import io
import json
from pathlib import Path
import runpy
import tarfile
import tempfile
import unittest


IMAGEAPI = runpy.run_path(str(Path(__file__).resolve().parent.parent / 'self-hosted/image_identity.py'))


def encoded(value):
    return json.dumps(value, separators=(',', ':')).encode()


def digest(value):
    return 'sha256:' + hashlib.sha256(value).hexdigest()


def blob(value):
    return 'blobs/sha256/' + value[7:]


class ImageIdentityTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.path = Path(self.temp.name) / 'images.tar'
        self.layer = b'fixture-layer-bytes'
        self.layer_id = digest(self.layer)
        self.config = {'architecture': 'arm64', 'os': 'linux',
                       'config': {'User': '9000', 'Cmd': ['serve']},
                       'rootfs': {'type': 'layers', 'diff_ids': [self.layer_id]}}
        self.raw_config = encoded(self.config)
        self.config_id = digest(self.raw_config)
        self.manifest = {'schemaVersion': 2, 'mediaType': 'application/vnd.oci.image.manifest.v1+json',
                         'config': {'mediaType': 'application/vnd.oci.image.config.v1+json',
                                    'digest': self.config_id, 'size': len(self.raw_config)},
                         'layers': [{'mediaType': 'application/vnd.oci.image.layer.v1.tar',
                                     'digest': self.layer_id, 'size': len(self.layer)}]}
        self.raw_manifest = encoded(self.manifest)
        self.manifest_id = digest(self.raw_manifest)
        self.index = {'schemaVersion': 2, 'mediaType': 'application/vnd.oci.image.index.v1+json',
                      'manifests': [{'mediaType': self.manifest['mediaType'], 'digest': self.manifest_id,
                                     'size': len(self.raw_manifest), 'platform': {'os': 'linux', 'architecture': 'arm64'}}]}
        self.raw_index = encoded(self.index)
        self.index_id = digest(self.raw_index)
        self.rows = [{'Config': blob(self.config_id), 'RepoTags': ['alt:test'], 'Layers': [blob(self.layer_id)]}]
        self.files = {blob(self.config_id): self.raw_config, blob(self.layer_id): self.layer,
                      blob(self.manifest_id): self.raw_manifest, blob(self.index_id): self.raw_index}

    def tearDown(self):
        self.temp.cleanup()

    def write(self, extras=()):
        with tarfile.open(self.path, 'w') as tar:
            for name, raw in {**self.files, 'manifest.json': encoded(self.rows)}.items():
                entry = tarfile.TarInfo(name); entry.size = len(raw); tar.addfile(entry, io.BytesIO(raw))
            for entry, raw in extras:
                tar.addfile(entry, io.BytesIO(raw) if raw is not None else None)

    def test_config_manifest_index_domains_resolve_same_content(self):
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            identity = archive.for_reference('docker.io/library/alt:test', 'arm64')
            for value in [self.config_id, self.manifest_id, self.index_id]:
                self.assertEqual(archive.for_id(value, 'arm64'), identity)

    def attestation(self):
        statement = b'{"_type":"https://in-toto.io/Statement/v0.1"}'
        config = encoded({'architecture': 'unknown', 'os': 'unknown', 'config': {},
                          'rootfs': {'type': 'layers', 'diff_ids': [digest(statement)]}})
        manifest = encoded({'schemaVersion': 2, 'mediaType': 'application/vnd.oci.image.manifest.v1+json',
                            'config': {'mediaType': 'application/vnd.oci.image.config.v1+json',
                                       'digest': digest(config), 'size': len(config)},
                            'layers': [{'mediaType': 'application/vnd.in-toto+json',
                                        'digest': digest(statement), 'size': len(statement)}]})
        self.files.update({blob(digest(statement)): statement, blob(digest(config)): config,
                           blob(digest(manifest)): manifest})
        return {'mediaType': 'application/vnd.oci.image.manifest.v1+json', 'digest': digest(manifest),
                'size': len(manifest), 'platform': {'architecture': 'unknown', 'os': 'unknown'},
                'annotations': {'vnd.docker.reference.digest': self.manifest_id,
                                'vnd.docker.reference.type': 'attestation-manifest'}}

    def reindex(self, children):
        del self.files[blob(self.index_id)]
        self.index['manifests'] += children
        self.raw_index = encoded(self.index)
        self.index_id = digest(self.raw_index)
        self.files[blob(self.index_id)] = self.raw_index

    def test_index_with_build_attestation_resolves_to_the_image(self):
        # what `docker image save` writes for a Buildx image in the containerd store
        self.reindex([self.attestation()])
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            identity = archive.for_reference('alt:test', 'arm64')
            self.assertEqual(archive.for_id(self.index_id, 'arm64'), identity)

    def test_index_naming_platforms_the_archive_does_not_hold_resolves(self):
        # what `docker image save` writes for a pulled multi-platform image
        other = digest(b'manifest of another platform')
        self.reindex([{'mediaType': self.manifest['mediaType'], 'digest': other, 'size': 28,
                       'platform': {'os': 'linux', 'architecture': 'amd64'}}])
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            identity = archive.for_reference('alt:test', 'arm64')
            self.assertEqual(archive.for_id(self.index_id, 'arm64'), identity)
            with self.assertRaises(ValueError): archive.for_id(self.index_id, 'amd64')

    def test_runnable_manifest_outside_the_archive_manifest_is_still_rejected(self):
        # only a child marked as having no platform is skipped
        child = self.attestation()
        child['platform'] = {'architecture': 'arm64', 'os': 'linux'}
        self.reindex([child])
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            with self.assertRaisesRegex(ValueError, 'absent from Docker archive manifest'):
                archive.for_id(self.index_id, 'arm64')

    def test_origin_handle_cannot_be_replaced_by_different_configuration(self):
        self.config['config']['Cmd'] = ['different-command']
        self.files[blob(self.config_id)] = encoded(self.config)
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            for value in [self.config_id, self.manifest_id, self.index_id]:
                with self.assertRaises(ValueError): archive.for_id(value, 'arm64')

    def test_changed_manifest_with_old_name_is_rejected(self):
        self.manifest['config']['size'] += 1
        self.files[blob(self.manifest_id)] = encoded(self.manifest)
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            with self.assertRaisesRegex(ValueError, 'identity differs'):
                archive.for_id(self.manifest_id, 'arm64')

    def test_bad_config_extent_with_valid_new_manifest_digest_rejected(self):
        self.manifest['config']['size'] += 1
        value = encoded(self.manifest); bad_id = digest(value); self.files[blob(bad_id)] = value
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            with self.assertRaisesRegex(ValueError, 'descriptor differs'): archive.for_id(bad_id, 'arm64')

    def test_wrong_architecture_rejected(self):
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            with self.assertRaises(ValueError): archive.for_reference('alt:test', 'amd64')
            with self.assertRaises(ValueError): archive.for_id(self.index_id, 'amd64')

    def test_duplicate_tag_resolution_rejected(self):
        self.rows += copy.deepcopy(self.rows)
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            with self.assertRaises(ValueError): archive.for_reference('alt:test', 'arm64')

    def test_missing_layer_rejected(self):
        del self.files[blob(self.layer_id)];self.write()
        with self.assertRaisesRegex(ValueError, 'missing image archive layer'): IMAGEAPI['Archive'](self.path)

    def test_layer_count_mismatch_rejected(self):
        self.rows[0]['Layers'] = [];self.write()
        with self.assertRaisesRegex(ValueError, 'layer count'): IMAGEAPI['Archive'](self.path)

    def test_duplicate_archive_path_rejected(self):
        entry = tarfile.TarInfo('manifest.json');entry.size = 2
        self.write([(entry, b'[]')])
        with self.assertRaisesRegex(ValueError, 'duplicate'): IMAGEAPI['Archive'](self.path)

    def test_archive_link_rejected(self):
        entry = tarfile.TarInfo('elsewhere');entry.type = tarfile.SYMTYPE;entry.linkname = '/etc/passwd'
        self.write([(entry, None)])
        with self.assertRaises(ValueError): IMAGEAPI['Archive'](self.path)

    def test_archive_traversal_rejected(self):
        entry = tarfile.TarInfo('../elsewhere');entry.size = 0
        self.write([(entry, b'')])
        with self.assertRaises(ValueError): IMAGEAPI['Archive'](self.path)

    def test_oversized_config_rejected(self):
        self.files[blob(self.config_id)] = self.raw_config + b' ' * (2 * 1024 * 1024)
        self.write()
        with self.assertRaisesRegex(ValueError, 'oversized'): IMAGEAPI['Archive'](self.path)

    def test_duplicate_json_fields_rejected(self):
        self.files[blob(self.config_id)] = b'{"os":"linux","os":"other"}'
        self.write()
        with self.assertRaisesRegex(ValueError, 'duplicate image metadata'): IMAGEAPI['Archive'](self.path)

    def test_ambiguous_index_rejected(self):
        self.index['manifests'] *= 2
        raw = encoded(self.index); value = digest(raw);self.files[blob(value)] = raw
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            with self.assertRaises(ValueError): archive.for_id(value, 'arm64')

    def test_unknown_digest_rejected(self):
        self.write()
        with IMAGEAPI['Archive'](self.path) as archive:
            with self.assertRaises(ValueError): archive.for_id('sha256:' + 'f'*64, 'arm64')

    def test_format_three_declared_config_must_match(self):
        self.write()
        manifest = {'format': 3, 'architecture': 'arm64', 'images': [
            {'id': self.index_id, 'reference': 'alt:test', 'config_digest': self.config_id}]}
        self.assertEqual(IMAGEAPI['bundle_identities'](self.path, manifest)[self.index_id]['config_digest'], self.config_id)
        manifest['images'][0]['config_digest'] = 'sha256:' + '0'*64
        with self.assertRaises(ValueError): IMAGEAPI['bundle_identities'](self.path, manifest)


if __name__ == "__main__":
    unittest.main()
