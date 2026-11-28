#!/usr/bin/env python3
"""Prepare and operate an explicit local alt installation. Never auto-migrate."""
import argparse
import hashlib
import ipaddress
import json
import os
from pathlib import Path
import re
import runpy
import secrets
import ssl
import subprocess
import sys
import time
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
IMAGES = runpy.run_path(str(HERE / 'image_identity.py'))


def regular(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected regular file: {path}")
    return path


def sha(path):
    with regular(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def bundle(directory):
    manifest = json.loads(regular(directory / 'bundle.json').read_text())
    if manifest['format'] not in (1, 2, 3) or manifest['product'] != 'alt-server':
        raise ValueError('unsupported server bundle')
    required = {'images.tar', 'compose.yaml', 'Caddyfile', 'manage.py', 'example-config.json', 'README.md', 'dependencies.json', 'LICENSE-MIT', 'LICENSE-APACHE', 'server-operator.md'}
    if manifest['format'] >= 2:
        required |= {'docs/task-remote.md', 'docs/change-links.md'}
    if manifest['format'] >= 3:
        required.add('image_identity.py')
    if set(manifest['files']) != required:
        raise ValueError('bundle file set is incomplete')
    for name in required:
        for parent in (directory / name).parents:
            if parent == directory:
                break
            if parent.is_symlink() or not parent.is_dir():
                raise ValueError('bundle document directory is not a regular directory')
    for name, digest in manifest['files'].items():
        if name not in required:
            raise ValueError('unexpected bundle path')
        if sha(directory / name) != digest:
            raise ValueError(f'bundle file changed: {name}')
    if manifest['architecture'] not in ('amd64', 'arm64') or len(manifest['images']) != 3:
        raise ValueError('unsupported bundle platform or image count')
    roles = [manifest[field] for field in ['application_image', 'database_image', 'edge_image']]
    if len(set(roles)) != 3:
        raise ValueError('bundle requires three distinct image roles')
    for value in roles:
        IMAGES['digest'](value)
    if {image['id'] for image in manifest['images']} != set(roles):
        raise ValueError('bundle images do not match their roles')
    for image in manifest['images']:
        if not isinstance(image['reference'], str) or not re.fullmatch(r'[a-z0-9][A-Za-z0-9._:/@-]{0,254}', image['reference']):
            raise ValueError('invalid bundle image reference')
        if manifest['format'] >= 3:
            IMAGES['digest'](image['config_digest'])
    return manifest


def write(path, value, uid, gid):
    raw = value.encode() if isinstance(value, str) else value
    with path.open('xb') as out:
        os.chmod(path, 0o600)
        out.write(raw)
        out.flush()
        os.fsync(out.fileno())
    if os.geteuid() == 0:
        os.chown(path, uid, gid)


def prepare(args):
    source = args.bundle.resolve()
    manifest = bundle(source)
    target = args.directory.absolute()
    if target.exists() or target.is_symlink():
        raise ValueError('installation destination must not exist')
    if not re.fullmatch(r'[a-z][a-z0-9_-]{0,48}', args.project):
        raise ValueError('project must be a lowercase Compose project identity')
    # an edge that takes connections from anywhere would take what any of
    # them says it forwards for, where they come through the gateway
    if args.front_proxy and args.bind != '127.0.0.1':
        raise ValueError('--front-proxy is for an edge only a proxy on this host connects to: keep --bind 127.0.0.1')
    origin = urlsplit(args.origin)
    if origin.scheme != 'https' or not origin.hostname or origin.username or origin.password or origin.path not in ['', '/'] or origin.query or origin.fragment:
        raise ValueError('public origin must be an explicit HTTPS origin')
    # Let the same server validator check canonical spelling at initialization.
    public_origin = args.origin.rstrip('/')
    uid = args.uid if args.uid is not None else (os.geteuid() or 9000)
    gid = args.gid if args.gid is not None else (os.getegid() or 9000)
    if uid <= 0 or gid <= 0:
        raise ValueError('application and TLS edge require non-root uid/gid')
    if os.geteuid() != 0 and (uid != os.geteuid() or gid != os.getegid()):
        raise ValueError('preparing another uid/gid requires root')
    subnet = ipaddress.ip_network(args.subnet)
    if subnet.version != 4 or not subnet.is_private or subnet.num_addresses < 8:
        raise ValueError('the subnet of the edge must be a private IPv4 network of eight addresses or more')
    gateway = str(subnet.network_address + 1)
    certificate = regular(args.certificate).read_bytes()
    private_key = regular(args.private_key).read_bytes()
    # Verify that the supplied certificate/key pair can actually serve TLS.
    ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER).load_cert_chain(args.certificate, args.private_key)
    local_images = IMAGES['resolve_loaded'](source, manifest)
    target.mkdir(mode=0o700)
    for name in ['config', 'secrets', 'operator', 'tls', 'data']:
        path = target / name
        path.mkdir(mode=0o700)
        if os.geteuid() == 0:
            os.chown(path, uid, gid)
    for name in ['compose.yaml', 'Caddyfile']:
        write(target / name, (source / name).read_bytes(), uid, gid)
    write(target / 'tls/certificate.pem', certificate, uid, gid)
    write(target / 'tls/private-key.pem', private_key, uid, gid)
    password = secrets.token_hex(32)
    write(target / 'secrets/database-password', password + '\n', uid, gid)
    write(target / 'secrets/database', f'host=/var/run/postgresql user=alt dbname=alt password={password}\n', uid, gid)
    write(target / 'secrets/receipt.key', secrets.token_bytes(32), uid, gid)
    write(target / 'secrets/email.key', new_email_key(), uid, gid)
    write(target / 'operator/admin.token', 'alt1_' + secrets.token_hex(32) + '\n', uid, gid)
    write(target / 'operator/initial-password', secrets.token_urlsafe(32) + '\n', uid, gid)
    config = json.loads((source / 'example-config.json').read_text())
    config['instance']['installation_id'] = 'alt-' + secrets.token_hex(16)
    config['instance']['workspace_id'] = 'workspace-' + secrets.token_hex(16)
    config['bytes_directory'] = '/var/lib/alt'
    config['receipt_key_file'] = '/run/alt/receipt.key'
    config['email_key_file'] = '/run/alt/email.key'
    config['browser'] = {'public_origin': public_origin, 'assets_directory': '/opt/alt/workbench', 'session_ttl_ms': 3_600_000}
    # The memory packs of pushes are verified in is the largest thing the server
    # takes, and the application container has 2g unless ALT_MEMORY says more:
    # the least the limits above allow. Raise the two together.
    config['http']['indexing_megabytes'] = 1376
    # The edge shares the network namespace of the application. A proxy on the
    # host reaches the edge from the gateway of its network, and the edge
    # passes on what that proxy says of a caller only where ALT_FRONT_PROXY
    # names it: naming the gateway here gives nothing to an edge that does not.
    config['http']['trusted_proxies'] = ['127.0.0.1', '::1', gateway]
    write(target / 'config/config.json', json.dumps(config, indent=2) + '\n', uid, gid)
    write(target / '.env', f'COMPOSE_PROJECT_NAME={args.project}\nALT_IMAGE={local_images["application_image"]}\nALT_DATABASE_IMAGE={local_images["database_image"]}\nALT_EDGE_IMAGE={local_images["edge_image"]}\nALT_UID={uid}\nALT_GID={gid}\nALT_BIND_ADDRESS={args.bind}\nALT_HTTPS_PORT={args.https_port or origin.port or 443}\nALT_SUBNET={subnet}\nALT_GATEWAY={gateway}\nALT_FRONT_PROXY={gateway if args.front_proxy else ""}\n', uid, gid)
    write(target / 'bundle-identity.json', json.dumps({'source_digest': manifest['source_digest'], 'architecture': manifest['architecture'], 'bundle_manifest_sha256': sha(source / 'bundle.json'), **local_images}, indent=2) + '\n', uid, gid)
    if os.geteuid() == 0:
        os.chown(target, uid, gid)
    print(json.dumps({'prepared': str(target), 'initialized': False, 'installation_id': config['instance']['installation_id'], 'login': 'owner', 'password_file': str(target / 'operator/initial-password')}))


def new_email_key():
    # the first key the addresses of accounts are digested with: its number and the key
    return '1 ' + secrets.token_hex(32) + '\n'


def email_key(args):
    # For an installation made before accounts had addresses: the key its
    # upgrade is told of. One that is there is never written over.
    directory = args.directory.resolve(strict=True)
    owner = regular(directory / 'secrets/receipt.key').stat()
    write(directory / 'secrets/email.key', new_email_key(), owner.st_uid, owner.st_gid)
    print(json.dumps({'created': str(directory / 'secrets/email.key'), 'kind': 'email_key'}))


def compose(directory, *args, image=None, stdin=None):
    directory = directory.resolve(strict=True)
    regular(directory / '.env')
    regular(directory / 'compose.yaml')
    # what the environment of Compose has is taken before the file of the installation
    environment = {**os.environ, 'ALT_IMAGE': image} if image else None
    subprocess.run(['docker', 'compose', '--project-directory', str(directory), '--env-file', str(directory / '.env'), '-f', str(directory / 'compose.yaml'), *args], check=True, env=environment, stdin=stdin)


def operator(directory, arguments, mounts=(), image=None, stdin=None):
    # This directory is mounted only for explicit operator jobs, never serve.
    options = ['run', '--rm', '--no-deps', '-v', f'{directory.resolve() / "operator"}:/operator:ro']
    # A command that is given a password or an address reads it from its standard
    # input, which a terminal of the container would stand in the place of.
    if stdin is not None or not sys.stdin.isatty():
        options.append('-T')
    for mount in mounts:
        options += ['-v', mount]
    compose(directory, *options, 'app', '--credential', '/operator/admin.token', *arguments, image=image, stdin=stdin)


def network_of(directory):
    """The project, the subnet and gateway of its default network as the files of the installation have them, and the subnets and gateways of that network as Docker has them (None where there is none)."""
    values = dict(line.split('=', 1) for line in regular(directory / '.env').read_text().splitlines() if '=' in line and not line.startswith('#'))
    project = values.get('COMPOSE_PROJECT_NAME') or directory.name
    written = (values.get('ALT_SUBNET') or '172.30.91.0/24', values.get('ALT_GATEWAY') or '172.30.91.1')
    found = subprocess.run(['docker', 'network', 'inspect', f'{project}_default', '--format', '{{json .IPAM.Config}}'], capture_output=True, text=True)
    if found.returncode and 'not found' not in found.stderr and 'No such network' not in found.stderr:
        raise ValueError(f'docker network inspect: {found.stderr.strip()}')
    if found.returncode:
        return project, written, None
    configs = json.loads(found.stdout) or []
    return project, written, [(config.get('Subnet'), config.get('Gateway')) for config in configs]


def strangers_on(directory, project):
    """The containers on the default network of the project that are not services of its Compose file: Compose cannot take the network down while they are on it, and one started by hand under the name of the project is not taken down with the services."""
    listed = subprocess.run(['docker', 'compose', '--project-directory', str(directory), '--env-file', str(directory / '.env'), '-f', str(directory / 'compose.yaml'), 'config', '--services'], capture_output=True, text=True, check=True)
    services = set(listed.stdout.split())
    found = subprocess.run(['docker', 'network', 'inspect', f'{project}_default', '--format', '{{json .Containers}}'], capture_output=True, text=True, check=True)
    strangers = []
    for container, endpoint in (json.loads(found.stdout) or {}).items():
        labels = subprocess.run(['docker', 'inspect', container, '--format', '{{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}}'], capture_output=True, text=True)
        of, _, service = labels.stdout.strip().partition(' ')
        if labels.returncode or of != project or service not in services:
            strangers.append(endpoint.get('Name') or container)
    return strangers


def start(directory, *services):
    # Compose makes a network anew where its configuration changed only when
    # the network carries the digest of the configuration it was made from:
    # one an older Compose made is kept as it is, on a subnet Docker chose,
    # and the gateway the edge and the application are told of is not where
    # a proxy on the host connects from. Such a network is taken down first,
    # and only where nothing but the services of the installation is on it: a
    # stranger on it would stop the taking down half way, the services down,
    # and nothing that is not a service is taken down with them.
    project, written, found = network_of(directory)
    if found is not None and written not in found:
        strangers = strangers_on(directory.resolve(strict=True), project)
        if strangers:
            raise ValueError(f'the network of the edge is to be made anew, and containers that are not of the installation are on it: {", ".join(strangers)}; disconnect them first')
        print(json.dumps({'network': found, 'written': written, 'taken_down': True}), file=sys.stderr)
        compose(directory, 'down')
    compose(directory, 'up', '-d', '--wait', *services)
    project, written, found = network_of(directory)
    if found is None or written not in found:
        raise ValueError(f'the network of the edge is {found}, where {written} is written down')


def initialize(args):
    directory = args.directory.resolve(strict=True)
    start(directory, 'database', 'edge')
    # Each operation uses the same server implementation as a standalone
    # operator. Failure preserves state for inspection; no destructive cleanup
    # or implicit retry is attempted.
    operator(directory, ['initialize'])
    operator(directory, ['bootstrap', 'owner', '--secret', '/operator/admin.token', '--expires-unix-ms', str(int(time.time()*1000) + 3_600_000)])
    operator(directory, ['browser-enable'])
    # the account of the actor the instance was bootstrapped as, its password on standard input
    with open(directory / 'operator/initial-password', 'rb') as password:
        operator(directory, ['account-create', '--login', 'owner', '--display-name', 'Owner', '--administrator', '--reserved-name', '--principal', 'owner'], stdin=password)
    compose(directory, 'up', '-d', '--wait', 'app')
    print(json.dumps({'initialized': True, 'password_file': str(directory / 'operator/initial-password'), 'bootstrap_token_lifetime_seconds': 3600}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='command', required=True)
    load = sub.add_parser('load', help='verify a trusted offline bundle and load its images')
    load.add_argument('--bundle', type=Path, required=True)
    prep = sub.add_parser('prepare', help='prepare a new empty installation directory')
    prep.add_argument('--bundle', type=Path, required=True)
    prep.add_argument('--directory', type=Path, required=True)
    prep.add_argument('--project', required=True)
    prep.add_argument('--origin', required=True)
    prep.add_argument('--certificate', type=Path, required=True)
    prep.add_argument('--private-key', type=Path, required=True)
    prep.add_argument('--bind', default='127.0.0.1', choices=['127.0.0.1', '0.0.0.0'])
    prep.add_argument('--https-port', type=int, help='host port of the HTTPS edge when a front proxy owns the public port (default: the port of --origin)')
    prep.add_argument('--front-proxy', action='store_true', help='another reverse proxy on this host forwards to the edge: the edge takes the address of a caller from what that proxy says (default: from the connection, whatever the caller says)')
    prep.add_argument('--subnet', default='172.30.91.0/24', help='private IPv4 network of the edge container; a second installation on one host needs another (default: %(default)s)')
    prep.add_argument('--uid', type=int)
    prep.add_argument('--gid', type=int)
    up = sub.add_parser('start', help='start every service, the network of the edge made anew first where it is not the one written down (after an upgrade)')
    up.add_argument('--directory', type=Path, required=True)
    init = sub.add_parser('initialize', help='initialize explicitly; never resume or migrate on restart')
    init.add_argument('--directory', type=Path, required=True)
    key = sub.add_parser('email-key', help='make the key the addresses of accounts are digested with, for an installation that has none (before upgrading to schema 25)')
    key.add_argument('--directory', type=Path, required=True)
    op = sub.add_parser('operator', help='run explicit server operator commands')
    op.add_argument('--directory', type=Path, required=True)
    op.add_argument('--mount', action='append', default=[], help='explicit Docker bind mount for input/output artifacts')
    op.add_argument('--image', help='the application image to run the command with, in place of ALT_IMAGE of the installation (a loaded image of a newer bundle, before upgrading to it)')
    op.add_argument('arguments', nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.command == 'load':
        manifest = bundle(args.bundle)
        machine = subprocess.check_output(['docker', 'info', '--format', '{{.Architecture}}'], text=True).strip()
        architecture = {'x86_64': 'amd64', 'aarch64': 'arm64', 'amd64': 'amd64', 'arm64': 'arm64'}.get(machine)
        if architecture != manifest['architecture']:
            raise ValueError('bundle architecture does not match Docker host')
        IMAGES['bundle_identities'](args.bundle / 'images.tar', manifest)
        subprocess.run(['docker', 'load', '--input', str(args.bundle / 'images.tar')], check=True)
        local_images = IMAGES['resolve_loaded'](args.bundle, manifest)
        print(json.dumps({'loaded': True, **local_images}))
    elif args.command == 'prepare':
        prepare(args)
    elif args.command == 'initialize':
        initialize(args)
    elif args.command == 'email-key':
        email_key(args)
    elif args.command == 'start':
        start(args.directory.resolve(strict=True))
        print(json.dumps({'started': True, 'network': network_of(args.directory.resolve(strict=True))[2]}))
    else:
        arguments = args.arguments[1:] if args.arguments[:1] == ['--'] else args.arguments
        if not arguments:
            raise ValueError('operator command is required')
        operator(args.directory, arguments, args.mount, args.image)


if __name__ == '__main__':
    try:
        main()
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError) as error:
        print(f'Operation stopped: {error}. Existing installation data was preserved; inspect the original operation before retrying.', file=sys.stderr)
        sys.exit(1)
