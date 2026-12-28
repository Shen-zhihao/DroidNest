#!/bin/zsh
# 在项目根目录生成包含本地运行引擎的 macOS 安装镜像。
set -euo pipefail

root=${0:A:h}
output="$root/DroidNest.dmg"
if (( $# )); then
  print -u2 "用法：./build.sh"
  exit 2
fi
if [[ -L "$output" || ( -e "$output" && ! -f "$output" ) ]]; then
  print -u2 "无法写入 $output，请检查现有路径。"
  exit 1
fi

if [[ -z "${GRADLE:-}" ]]; then
  for home in "${GRADLE_USER_HOME:-$HOME/.gradle}" "$HOME/.gradle"; do
    candidates=("$home"/wrapper/dists/gradle-8.11.1-{bin,all}/*/gradle-8.11.1/bin/gradle(N*))
    if (( ${#candidates} )); then
      export GRADLE="${candidates[1]}"
      break
    fi
  done
fi
if ! command -v "${GRADLE:-gradle}" >/dev/null; then
  print -u2 "未找到 Gradle。请安装 Gradle 8.11.1 或设置 GRADLE 指向可执行文件。"
  exit 1
fi

work=$(mktemp -d "$root/.droidnest-build.XXXXXXXX")
trap 'find "$work" -depth -delete' EXIT
trap 'exit 1' INT TERM HUP
mkdir "$work/image"
app="$work/image/DroidNest.app"

# 成功时仅在标准输出中返回安装包路径，失败时显示构建日志。
if ! "$root/scripts/package-macos-app.sh" --local-engine "$app" >"$work/build.log" 2>&1; then
  cat "$work/build.log" >&2
  exit 1
fi
codesign --verify --deep --strict "$app"
ln -s /Applications "$work/image/Applications"
hdiutil create -quiet -format UDZO -fs HFS+ -volname DroidNest \
  -srcfolder "$work/image" "$work/DroidNest.dmg"
hdiutil verify -quiet "$work/DroidNest.dmg"
mv -f "$work/DroidNest.dmg" "$output"
print -r -- "$output"
