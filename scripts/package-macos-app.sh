#!/bin/zsh
set -euo pipefail

project_root="$(cd "$(dirname "$0")/.." && pwd)"
app_bundle="${1:-$project_root/dist/DroidNest.app}"

if [[ -e "$app_bundle" || -L "$app_bundle" ]]; then
  print -u2 "output already exists: $app_bundle"
  exit 1
fi

runtime_manifest="$project_root/runtime/Cargo.toml"
runtime_target="${CARGO_TARGET_DIR:-$project_root/runtime/target}"
runtime_binary="$runtime_target/release/droidnest-runtime"
cargo build --manifest-path "$runtime_manifest" --locked --release --target-dir "$runtime_target" --bin droidnest-runtime

swift build --package-path "$project_root/macOS" --configuration release --product DroidNest
swift_bin_dir="$(swift build --package-path "$project_root/macOS" --configuration release --show-bin-path)"
swift_binary="$swift_bin_dir/DroidNest"
if [[ ! -x "$swift_binary" ]]; then
  print -u2 "DroidNest executable was not produced at $swift_binary"
  exit 1
fi

mkdir -p "$app_bundle/Contents/MacOS" "$app_bundle/Contents/Helpers" "$app_bundle/Contents/Resources/Licenses"
cp "$swift_binary" "$app_bundle/Contents/MacOS/DroidNest"
cp "$runtime_binary" "$app_bundle/Contents/Helpers/droidnest-runtime"
cp "$project_root/macOS/Resources/Info.plist" "$app_bundle/Contents/Info.plist"
cp "$project_root/runtime/third-party/elf-LICENSE-MIT" "$app_bundle/Contents/Resources/Licenses/"
chmod +x "$app_bundle/Contents/MacOS/DroidNest" "$app_bundle/Contents/Helpers/droidnest-runtime"

print "Packaged $app_bundle"
