# SPDX-License-Identifier: AGPL-3.0-or-later

project(
  'sbox',
  version: run_command(
    find_program('python3', native: true, version: '>=3.11'),
    '-c', '''
import sys
import tomllib
with open(sys.argv[1], 'rb') as manifest:
    print(tomllib.load(manifest)['package']['version'])
''',
    files('Cargo.toml'),
    check: true,
  ).stdout().strip(),
  license: 'AGPL-3.0-or-later',
  meson_version: '>=1.1.0',
  default_options: ['buildtype=release'],
)

cargo = find_program('cargo', native: true)
python = find_program('python3', native: true)
cargo_args = ['--target-dir', meson.current_build_dir() / 'cargo']

target = meson.get_external_property('cargo_target', '')
if meson.is_cross_build() and target == ''
  error('Set cargo_target in the [properties] section of the cross file')
endif
if target != ''
  cargo_args += ['--target', target]
endif

buildtype = get_option('buildtype')
if buildtype in ['release', 'debugoptimized']
  cargo_args += ['--profile', buildtype]
elif buildtype != 'debug'
  error('Choose --buildtype=debug, --buildtype=debugoptimized or --buildtype=release')
endif

custom_target(
  'sbox',
  output: 'sbox',
  command: [
    python, files('build-aux/cargo-build.py'), cargo,
    meson.current_source_dir(), '@OUTPUT@', cargo_args,
  ],
  # Cargo tracks Rust sources, build scripts and their inputs.
  build_always_stale: true,
  build_by_default: true,
  install: true,
  install_dir: get_option('bindir'),
  install_mode: 'rwxr-xr-x',
)

install_data(
  'examples/config.toml',
  'examples/sandbox.toml',
  install_dir: get_option('datadir') / 'sbox' / 'examples',
  install_tag: 'doc',
)

install_data(
  'COPYING',
  install_dir: get_option('datadir') / 'licenses' / 'sbox',
  install_tag: 'doc',
)
