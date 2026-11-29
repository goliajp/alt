"""The network the edge and the application of an installation are on: what its files say it is, what Docker has, and bringing services up on the one that is written down. `manage.py` loads this file from beside itself."""
import json
import subprocess
import sys


def regular(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected regular file: {path}")
    return path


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


def start(compose, directory, *services):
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
