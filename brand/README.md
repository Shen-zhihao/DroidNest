# DroidNest 品牌资源

![图标、横版标志、竖版标志与单色图形](preview.png)

## 使用场景

| 场景 | 文件 | 用法 |
| --- | --- | --- |
| macOS 应用、Dock、访达 | [DroidNest.icns](macOS/DroidNest.icns) · [全部 10 个尺寸](macOS/DroidNest.iconset/) | 已留出外沿，打包时直接使用 ICNS |
| 菜单栏 | [1×](macOS/DroidNestTemplate.png) · [2×](macOS/DroidNestTemplate@2x.png) | 18 pt 单色模板，由系统决定前景色 |
| 通用应用图标 | [SVG](app-icon.svg) · [1024 px PNG](app-icon.png) | 黑色圆角底，四角透明 |
| 横版组合 | [浅色背景](logo/horizontal-black.svg) · [深色背景](logo/horizontal-lime.svg) · [反白](logo/horizontal-white.svg) | 网站页眉、文档 |
| 竖版组合 | [浅色背景](logo/stacked-black.svg) · [深色背景](logo/stacked-lime.svg) · [反白](logo/stacked-white.svg) | 启动页、封面 |
| 独立标识 | [墨黑](logo/mark-black.svg) · [荧光绿](logo/mark-lime.svg) · [白色](logo/mark-white.svg) | 头像、角标、小尺寸图标 |
| 独立字标 | [墨黑](logo/wordmark-black.svg) · [白色](logo/wordmark-white.svg) | 品牌名称单独出现时使用 |
| GitHub | [头像](github/avatar.png) · [横幅](github/banner.png) | 头像保留圆形裁切空间，横幅比例为 4∶1 |

每个 SVG 都有同名 PNG。字标使用 Avenir Next Bold 转曲，展示时无需安装字体。

## 颜色与留白

- 荧光绿 `#C3F96D` 用于深色背景上的图形。墨黑 `#101010` 用于应用图标底色和浅色背景的字标。反白使用 `#FFFFFF`。
- 保留右上方单天线和镂空双眼，按等比缩放。标志四周至少留出一个眼睛直径的空间。
- 横版建议最小宽度为 120 px。空间更小时使用独立图形，菜单栏使用专用模板。
- 保留 DroidNest 中大写的 D 和 N。避免在标志上添加描边、渐变、阴影或额外天线。

## 从源码重新导出

在 macOS 的项目根目录运行下列命令。生成器与菜单栏共用同一份矢量轮廓。重新生成后运行 `./build.sh` 即可更新安装镜像。

```sh
(
  set -e
  work="$(mktemp -d)"
  trap 'find "$work" -depth -delete' EXIT
  swiftc scripts/generate-brand.swift macOS/Sources/DroidNest/DroidNestMark.swift -o "$work/generate-brand"
  "$work/generate-brand"
)
```
