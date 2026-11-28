#!/usr/bin/env bash
# Encrypts (or decrypts) a test file with FileMaker Server's FMDeveloperTool
# in the local test VM, external container storage included (see
# tools/oracle/README.md, "FileMaker Server VM").
#
#   tools/oracle/fms_encrypt.sh file.fmp12 outdir [enable|remove]
#
# Uploads the file and the `Files/` folder next to it (its external
# container storage), runs `--enableEncryption` (or `--removeEncryption`)
# with account Admin and an empty password, and downloads what it wrote
# (`<name>.fmp12` and its `Files/` folder) into outdir.
#
# Environment: FMS_EAR (encryption password, default test123: test
# passwords only), FMS_SHARED (shared id, default basecraft), FMS_HINT,
# FMS_KEEP_OPEN=1 (`-keep_open_storage`), and FMS_SSH / FMS_PORT / FMS_KEY
# as in fms_check.sh.
set -euo pipefail
f=${1:?usage: fms_encrypt.sh file.fmp12 outdir [enable|remove]}
out=${2:?usage: fms_encrypt.sh file.fmp12 outdir [enable|remove]}
mode=${3:-enable}
host=${FMS_SSH:-basecraft@127.0.0.1}
port=${FMS_PORT:-2222}
key=${FMS_KEY:-$HOME/.ssh/basecraft_vm}
opts=(-i "$key" -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR)
tool='/opt/FileMaker/FileMaker Server/Database Server/bin/FMDeveloperTool'
name=$(basename "$f")
q() { printf %q "$1"; }
dir=$(ssh "${opts[@]}" -p "$port" "$host" 'mktemp -d')
trap 'ssh "${opts[@]}" -p "$port" "$host" "rm -rf $dir"' EXIT
ssh "${opts[@]}" -p "$port" "$host" "mkdir -p $dir/in $dir/out"
scp -q "${opts[@]}" -P "$port" "$f" "$host:$dir/in/$name"
src=$(dirname "$f")/Files
[ -d "$src" ] && scp -q -r "${opts[@]}" -P "$port" "$src" "$host:$dir/in/Files"
ear=$(q "${FMS_EAR:-test123}")
if [ "$mode" = remove ]; then
  cmd="--removeEncryption in/$name Admin '' -t out/$name -e $ear"
else
  cmd="--enableEncryption in/$name Admin '' -t out/$name -s $(q "${FMS_SHARED:-basecraft}") -p $ear"
  [ -n "${FMS_HINT:-}" ] && cmd="$cmd -h $(q "$FMS_HINT")"
  [ "${FMS_KEEP_OPEN:-}" = 1 ] && cmd="$cmd -o"
fi
status=0
ssh "${opts[@]}" -p "$port" "$host" "cd $dir && timeout -k 5 120 '$tool' $cmd" || status=$?
# What it wrote, also after an error (853: a container not carried over).
mkdir -p "$out"
scp -q -r "${opts[@]}" -P "$port" "$host:$dir/out/." "$out/"
exit $status
