#!/usr/bin/env python3
"""Debian 13 (amd64) package of GameShift, from the release binaries of this tree.

Uses the system GTK4/libadwaita/Vulkan (no bundled libraries): dependencies are
computed by dpkg-shlibdeps. The privileged controller, the user agent, their systemd
units and the Polkit policy keep their fixed paths; the package marks itself with
/usr/lib/gameshift/packaged so GameShift only enrolls the account, never rewrites files.
Third-party Rust notices come from the AppImage assembly (--appdir-only).
"""
import argparse
import gzip
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
BINARIES = ['gameshift-gui', 'gameshift-cpu', 'gameshift-system-bench', 'aurelia-host-bench']
PRIVILEGED = ['gameshift-control', 'gameshift-profiles']

POSTINST = '''#!/bin/sh
set -e
if [ "$1" = configure ] && [ -d /run/systemd/system ]; then
    systemctl daemon-reload >/dev/null 2>&1 || true
    # An account already enrolled (earlier install or AppImage) keeps its controls.
    if [ -f /etc/gameshift-control/owner ]; then
        systemctl enable gameshift-control.socket >/dev/null 2>&1 || true
        systemctl try-restart gameshift-control.service >/dev/null 2>&1 || true
        systemctl restart gameshift-control.socket >/dev/null 2>&1 || true
    fi
fi
exit 0
'''
PRERM = '''#!/bin/sh
set -e
if [ "$1" = remove ] && [ -d /run/systemd/system ]; then
    systemctl disable --now gameshift-control.socket >/dev/null 2>&1 || true
    systemctl stop gameshift-control.service >/dev/null 2>&1 || true
fi
exit 0
'''
POSTRM = '''#!/bin/sh
set -e
if [ "$1" = purge ]; then
    rm -f /etc/gameshift-control/owner
    rmdir /etc/gameshift-control 2>/dev/null || true
fi
if [ -d /run/systemd/system ]; then
    systemctl daemon-reload >/dev/null 2>&1 || true
fi
exit 0
'''
COPYRIGHT = '''Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: GameShift
Source: https://github.com/getsugah/gameshift

Files: *
Copyright: 2026 GameShift contributors
License: GPL-3.0-or-later
 On Debian systems, the complete text of the GNU General Public License
 version 3 can be found in /usr/share/common-licenses/GPL-3.

Files: usr/share/doc/gameshift/licenses/*
Comment: Statically linked Rust dependencies, each under its own licence
 (notices copied from their sources, see inventory.json).
'''


def run(args, **kwargs):
    return subprocess.run([str(a) for a in args], check=True, **kwargs)


def debian_version(version: str) -> str:
    # 0.5.0-alpha.6 sorts before 0.5.0 only with a tilde: 0.5.0~alpha6.
    base, _, pre = version.partition('-')
    return f"{base}~{pre.replace('.', '')}" if pre else base


def install(source: Path, target: Path, mode: int):
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, target)
    target.chmod(mode)


def main():
    os.umask(0o022)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary-dir', type=Path, default=ROOT / 'target/release')
    parser.add_argument('--revision', default='1')
    parser.add_argument('--output-dir', type=Path, default=ROOT / 'dist')
    args = parser.parse_args()
    version = tomllib.loads((ROOT / 'Cargo.toml').read_text())['workspace']['package']['version']
    deb_version = f'{debian_version(version)}-{args.revision}'
    output = (args.output_dir / f'gameshift_{deb_version}_amd64.deb').resolve()
    if output.exists():
        parser.error(f'Paquet existant conservé : {output}')
    binary_dir = args.binary_dir.resolve()
    for name in BINARIES + PRIVILEGED + ['libgameshift_layer.so']:
        if not (binary_dir / name).is_file():
            parser.error(f'Binaire absent : {binary_dir / name} (cargo build --release --workspace)')

    # Rust licence notices, gathered by the AppImage recipe.
    appdir = Path(run(['python3', ROOT / 'packaging/build_appimage.py', '--skip-build', '--sysroot', '/',
                       '--binary-dir', binary_dir, '--appdir-only', '--appimagetool', '/bin/true'],
                      capture_output=True, text=True).stdout.strip().splitlines()[-1])
    work = Path(tempfile.mkdtemp(prefix='deb-', dir=ROOT / 'target'))
    root = work / 'root'
    private = root / 'usr/lib/gameshift/bin'
    for name in BINARIES:
        install(binary_dir / name, private / name, 0o755)
    install(binary_dir / 'libgameshift_layer.so', private / 'libgameshift_layer.so', 0o644)
    for name in PRIVILEGED:
        install(binary_dir / name, root / 'usr/libexec' / name, 0o755)
    # Debug symbols stay in the build tree.
    run(['strip', '--strip-unneeded', *(private / n for n in BINARIES), private / 'libgameshift_layer.so',
         *(root / 'usr/libexec' / n for n in PRIVILEGED)])
    (root / 'usr/lib/gameshift/packaged').write_text(f'{version}\n')
    (root / 'usr/lib/gameshift/packaged').chmod(0o644)
    (root / 'usr/bin').mkdir(parents=True)
    os.symlink('../lib/gameshift/bin/gameshift-gui', root / 'usr/bin/gameshift-gui')
    control = ROOT / 'packaging/control'
    install(control / 'gameshift-control.socket', root / 'usr/lib/systemd/system/gameshift-control.socket', 0o644)
    install(control / 'gameshift-control.service', root / 'usr/lib/systemd/system/gameshift-control.service', 0o644)
    install(control / 'gameshift-profiles.service', root / 'usr/lib/systemd/user/gameshift-profiles.service', 0o644)
    install(control / 'io.github.gameshift.control.policy',
            root / 'usr/share/polkit-1/actions/io.github.gameshift.control.policy', 0o644)
    install(ROOT / 'packaging/gameshift.desktop', root / 'usr/share/applications/gameshift.desktop', 0o644)
    install(ROOT / 'packaging/gameshift.svg', root / 'usr/share/icons/hicolor/scalable/apps/gameshift.svg', 0o644)
    docs = root / 'usr/share/doc/gameshift'
    docs.mkdir(parents=True)
    (docs / 'copyright').write_text(COPYRIGHT)
    for name in ['README.md', 'DEPENDENCIES.md']:
        shutil.copyfile(ROOT / name, docs / name)
    with gzip.GzipFile(docs / 'CHANGELOG.md.gz', 'wb', mtime=0) as stream:
        stream.write((ROOT / 'CHANGELOG.md').read_bytes())
    date = subprocess.run(['date', '-R'], capture_output=True, text=True, env={**os.environ, 'LC_ALL': 'C'}).stdout.strip()
    with gzip.GzipFile(docs / 'changelog.Debian.gz', 'wb', mtime=0) as stream:
        stream.write(f'''gameshift ({deb_version}) unstable; urgency=medium

  * Upstream release {version}: see /usr/share/doc/gameshift/CHANGELOG.md.gz.

 -- GameShift <noreply@gameshift.invalid>  {date}
'''.encode())
    cargo_notices = appdir / 'usr/share/licenses/cargo'
    if cargo_notices.is_dir():
        shutil.copytree(cargo_notices, docs / 'licenses')
    for path in docs.rglob('*'):
        path.chmod(0o755 if path.is_dir() else 0o644)

    # Runtime dependencies from the ELF files, plus what is used through programs.
    debian = work / 'debian'
    debian.mkdir()
    (debian / 'control').write_text('Source: gameshift\n\nPackage: gameshift\nArchitecture: amd64\n')
    elves = [private / n for n in BINARIES] + [private / 'libgameshift_layer.so'] + [root / 'usr/libexec' / n for n in PRIVILEGED]
    shlibs = run(['dpkg-shlibdeps', '-O', '--ignore-missing-info', *elves], cwd=work,
                 capture_output=True, text=True).stdout
    depends = shlibs.split('shlibs:Depends=', 1)[1].strip()
    # Loaded at run time (Vulkan benchmark, layer) and used through programs.
    depends += ', libvulkan1, fonts-inter, pkexec, polkitd, systemd'
    for path in root.rglob('*'):
        if path.is_dir() and not path.is_symlink():
            path.chmod(0o755)
    root.chmod(0o755)
    size = sum(p.stat().st_size for p in root.rglob('*') if p.is_file() and not p.is_symlink()) // 1024
    meta = root / 'DEBIAN'
    meta.mkdir()
    (meta / 'control').write_text(f'''Package: gameshift
Version: {deb_version}
Architecture: amd64
Maintainer: GameShift <noreply@gameshift.invalid>
Installed-Size: {size}
Depends: {depends}
Recommends: mesa-vulkan-drivers
Section: utils
Priority: optional
Homepage: https://github.com/getsugah/gameshift
Description: Radeon monitoring, benchmarks, game statistics and GPU profiles
 GameShift follows CPU and GPU sensors, measures performance with the Aurelia
 benchmarks, records FPS of games through an optional Vulkan layer and applies
 validated AMDGPU profiles (fan, power, clocks) through a small privileged
 controller. Experimental software, provided without warranty.
''')
    for name, body in [('postinst', POSTINST), ('prerm', PRERM), ('postrm', POSTRM)]:
        (meta / name).write_text(body)
        (meta / name).chmod(0o755)
    sums = []
    for path in sorted(p for p in root.rglob('*') if p.is_file() and not p.is_symlink() and 'DEBIAN' not in p.parts):
        sums.append(f'{hashlib.md5(path.read_bytes()).hexdigest()}  {path.relative_to(root)}')
    (meta / 'md5sums').write_text('\n'.join(sums) + '\n')
    output.parent.mkdir(parents=True, exist_ok=True)
    run(['dpkg-deb', '--root-owner-group', '-Zxz', '--build', root, output], stdout=subprocess.DEVNULL)
    print(output)


if __name__ == '__main__':
    main()
