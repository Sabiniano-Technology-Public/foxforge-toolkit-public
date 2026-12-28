"""Fetch pinned third-party test engines in the runner's ephemeral directory."""
import base64
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import zipfile

if not __debug__ or sys.version_info[:2] != (3, 13):
    sys.exit('Engine checks need CPython 3.13 with assertions enabled')
base = Path(tempfile.mkdtemp(dir=os.environ['RUNNER_TEMP']))
print(sys.version, flush=True)


def fetch(url, target):
    subprocess.run(['curl', '--disable', '-fsS', '--proto', '=https', '--max-time', '120',
                    '--retry', '2', url, '-o', target], check=True)


def expose(name, directory):
    with open(os.environ['GITHUB_ENV'], 'a') as env:
        print(f'FOXFORGE_{name}_DIR={directory}', file=env)


for package, version, digest in [
    ('curves', '2.5.2', '3bU/EFdhd0MOqZOtnbY3LleUMT4ZFoGJxSWo8vZkmDnsxcQ3iUPHJ0F9PV6nQHo3RAaAG9VGy/OJYQUCk93meQ=='),
    ('hashes', '2.5.1', 'mhnBGOEFngMqupzVZ3fN0kiDrb5SMM9mXnG3FE4FlUSR+wRlaUr1P5GGvTc7aaiZfW5ZtDwPMILuy7IyNpIE4g=='),
]:
    src = base / 'package.tgz'
    fetch(f'https://registry.npmjs.org/@noble/{package}/-/{package}-{version}.tgz', src)
    assert hashlib.sha512(src.read_bytes()).digest() == base64.b64decode(digest)
    with tarfile.open(src) as archive:
        archive.extractall(base, filter='data')
    dest = base / 'node_modules' / '@noble' / package
    dest.parent.mkdir(parents=True, exist_ok=True)
    (base / 'package').rename(dest)
    meta = json.loads((dest / 'package.json').read_bytes())
    assert meta['name'] == '@noble/' + package and meta['version'] == version and meta['license'] == 'MIT'
    assert meta.get('dependencies', {}) == ({'@noble/hashes':'2.5.1'} if package == 'curves' else {})
    print(f'Staged @noble/{package} {version} (MIT)', flush=True)
expose('NOBLE', base / 'node_modules')


def wheel(name, version, filename, sha, key, license_id):
    fetch(f'https://pypi.org/pypi/{name}/{version}/json', base/'meta')
    info = json.loads((base/'meta').read_bytes())
    assert info['info']['license_expression'] == license_id
    item, = [item for item in info['urls'] if item['filename'] == filename]
    assert item['url'].startswith('https://files.pythonhosted.org/')
    assert item['digests']['sha256'] == sha and not item['yanked']
    src = base / filename
    fetch(item['url'], src)
    with src.open('rb') as stream:
        assert hashlib.file_digest(stream, 'sha256').hexdigest() == sha
    with zipfile.ZipFile(src) as archive:
        archive.extractall(base / name)
    src.unlink()
    print(f'Staged {name} {version} ({license_id})', flush=True)
    expose(key, base / name)


wheel('tantivy', '0.27.0', 'tantivy-0.27.0-cp311-abi3-manylinux_2_17_x86_64.manylinux2014_x86_64.whl',
      '2d5d5ac2f16038b7ea4cfc10839d20dbec87b5a96076b0984b493e410c1a8415', 'TANTIVY', 'MIT')
wheel('pyarrow', '27.0.0', 'pyarrow-27.0.0-cp313-cp313-manylinux_2_28_x86_64.whl',
      '21cd19d77ca7c8a448bca363470416e146044a275e979388f403b976fc74817d', 'ARROW', 'Apache-2.0')
