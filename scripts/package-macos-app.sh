#!/bin/zsh
set -euo pipefail

project_root="$(cd "$(dirname "$0")/.." && pwd)"
with_engine=0
if [[ "${1:-}" == "--local-engine" ]]; then
  with_engine=1
  shift
fi
if (( $# > 1 )); then
  print -u2 "usage: $0 [--local-engine] [path/to/DroidNest.app]"
  exit 2
fi
destination="${1:-$project_root/dist/DroidNest.app}"

if [[ -e "$destination" || -L "$destination" ]]; then
  print -u2 "output already exists: $destination"
  exit 1
fi

mkdir -p "$(dirname "$destination")"
scratch="$(mktemp -d "$(dirname "$destination")/.droidnest-package.XXXXXXXX")"
scratch=${scratch:A}
trap 'find "$scratch" -depth -delete' EXIT
trap 'exit 1' INT TERM HUP
app_bundle="$scratch/DroidNest.app"
swift_scratch="${SWIFT_SCRATCH_PATH:-$scratch/swift}"

runtime_manifest="$project_root/runtime/Cargo.toml"
runtime_target="${CARGO_TARGET_DIR:-$scratch/cargo}"
runtime_binary="$runtime_target/release/droidnest-runtime"
cargo build --manifest-path "$runtime_manifest" --locked --release --target-dir "$runtime_target" --bin droidnest-runtime

swift build --scratch-path "$swift_scratch" --package-path "$project_root/macOS" --configuration release --product DroidNest
swift_bin_dir="$(swift build --scratch-path "$swift_scratch" --package-path "$project_root/macOS" --configuration release --show-bin-path)"
swift_binary="$swift_bin_dir/DroidNest"
if [[ ! -x "$swift_binary" ]]; then
  print -u2 "DroidNest executable was not produced at $swift_binary"
  exit 1
fi

mkdir -p "$app_bundle/Contents/MacOS" "$app_bundle/Contents/Helpers" "$app_bundle/Contents/Resources/Licenses"
cp "$swift_binary" "$app_bundle/Contents/MacOS/DroidNest"
cp "$runtime_binary" "$app_bundle/Contents/Helpers/droidnest-runtime"
cp "$project_root/macOS/Resources/Info.plist" "$app_bundle/Contents/Info.plist"
cp "$project_root/brand/macOS/DroidNest.icns" "$app_bundle/Contents/Resources/"
cp "$project_root/runtime/third-party/elf-LICENSE-MIT" "$app_bundle/Contents/Resources/Licenses/"
chmod +x "$app_bundle/Contents/MacOS/DroidNest" "$app_bundle/Contents/Helpers/droidnest-runtime"

if (( with_engine )); then
  java_home="$(/usr/libexec/java_home -v 21)"
  resources="$app_bundle/Contents/Resources"
  export JAVA_HOME="$java_home"
  "${GRADLE:-gradle}" -p "$project_root/engine" --no-daemon \
    --project-cache-dir "$scratch/project" "-Poutput=$scratch/build" stageEngine
  mv "$scratch/build/worker" "$resources/AndroidEngine"
  cp "$project_root/engine/worker.sb" "$resources/AndroidEngine/"
  cp "$project_root/engine/"{gradle.lockfile,README.md} "$resources/Licenses/"
  cp "$project_root/engine/third-party/jcodec-LICENSE" "$resources/Licenses/"
  cp "$project_root/LICENSE" "$resources/Licenses/DroidNest"
  "$java_home/bin/jlink" --add-modules java.se,jdk.unsupported,jdk.zipfs,jdk.charsets,jdk.localedata,jdk.crypto.ec,jdk.management \
    --strip-debug --no-man-pages --no-header-files --compress=zip-6 --output "$resources/Java"
  [[ -x "$resources/Java/bin/java" && -r "$resources/AndroidEngine/dev/droidnest/engine/SessionMain.class" ]]
  codesign --force --sign - --timestamp=none "$app_bundle/Contents/Helpers/droidnest-runtime"
  codesign --force --sign - --timestamp=none "$app_bundle"
  codesign --verify --strict "$app_bundle"
fi

mv -n "$app_bundle" "$destination"
[[ ! -d "$app_bundle" ]]
print "Packaged $destination"
