import DroidNestCore
import SwiftUI

struct ApkDetailView: View {
  let artifact: ApkArtifact
  let isRuntimeRunning: Bool
  let onLaunch: () -> Void
  let onRemove: () -> Void

  private var packageInfo: ApkPackageInfo {
    artifact.packageInfo
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      header
        .padding(.horizontal, 24)
        .padding(.vertical, 20)
      Divider()
      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          infoCard
          permissionsCard
        }
        .padding(24)
        .frame(maxWidth: 760, alignment: .leading)
        .frame(maxWidth: .infinity, alignment: .center)
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
  }

  private var header: some View {
    HStack(alignment: .center, spacing: 16) {
      Image(systemName: "shippingbox.fill")
        .font(.system(size: 28, weight: .semibold))
        .foregroundStyle(.tint)
        .frame(width: 64, height: 64)
        .background(.tint.opacity(0.12), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
      VStack(alignment: .leading, spacing: 4) {
        Text(artifact.displayName)
          .font(.title2.weight(.semibold))
          .lineLimit(2)
        Text(packageInfo.packageName)
          .font(.callout.monospaced())
          .foregroundStyle(.secondary)
          .textSelection(.enabled)
          .lineLimit(2)
          .truncationMode(.middle)
      }
      Spacer(minLength: 16)
      Button(isRuntimeRunning ? "停止运行时" : "启动运行时", action: onLaunch)
        .buttonStyle(.borderedProminent)
        .help(isRuntimeRunning ? "停止运行时进程" : "启动运行时进程")
      Menu {
        Button("移除安装", role: .destructive, action: onRemove)
      } label: {
        Image(systemName: "ellipsis.circle")
      }
      .menuStyle(.borderlessButton)
      .help("应用操作")
    }
    .frame(maxWidth: 760, alignment: .leading)
    .frame(maxWidth: .infinity, alignment: .center)
  }

  private var infoCard: some View {
    GroupBox {
      Grid(alignment: .leading, horizontalSpacing: 20, verticalSpacing: 12) {
        GridRow(alignment: .firstTextBaseline) {
          InfoLabel("包名")
          Text(packageInfo.packageName)
            .font(.body.monospaced())
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        Divider()
          .gridCellColumns(2)
        GridRow(alignment: .firstTextBaseline) {
          InfoLabel("版本名称")
          valueText(packageInfo.versionName, fallback: "未声明", monospaced: false)
        }
        GridRow(alignment: .firstTextBaseline) {
          InfoLabel("版本号")
          valueText(packageInfo.versionCode.map(String.init), fallback: "未声明", monospaced: true)
        }
        Divider()
          .gridCellColumns(2)
        GridRow(alignment: .top) {
          InfoLabel("ABI")
          abiContent
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(4)
    } label: {
      Label("应用信息", systemImage: "info.circle")
    }
  }

  private var permissionsCard: some View {
    GroupBox {
      if packageInfo.permissions.isEmpty {
        HStack(spacing: 8) {
          Image(systemName: "checkmark.shield")
            .foregroundStyle(.secondary)
          Text("未申请任何权限")
            .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 4)
      } else {
        VStack(alignment: .leading, spacing: 0) {
          ForEach(Array(packageInfo.permissions.enumerated()), id: \.offset) {
            index, permission in
            if index > 0 {
              Divider()
            }
            HStack(alignment: .firstTextBaseline, spacing: 10) {
              Image(systemName: "lock.fill")
                .font(.caption2)
                .foregroundStyle(.secondary)
                .frame(width: 16)
              Text(permission)
                .font(.callout.monospaced())
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.vertical, 7)
          }
        }
        .padding(.vertical, 2)
      }
    } label: {
      HStack(spacing: 8) {
        Label("请求的权限", systemImage: "lock.shield")
        Spacer()
        Text("\(packageInfo.permissions.count) 项")
          .font(.caption)
          .foregroundStyle(.secondary)
      }
    }
  }

  @ViewBuilder
  private func valueText(_ value: String?, fallback: String, monospaced: Bool) -> some View {
    if let value, value.isEmpty == false {
      Text(value)
        .font(monospaced ? .body.monospaced() : .body)
        .textSelection(.enabled)
        .fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, alignment: .leading)
    } else {
      Text(fallback)
        .foregroundStyle(.secondary)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
  }

  @ViewBuilder
  private var abiContent: some View {
    if packageInfo.abis.isEmpty {
      Text("未包含原生库")
        .foregroundStyle(.secondary)
        .frame(maxWidth: .infinity, alignment: .leading)
    } else {
      FlowLayout(spacing: 8) {
        ForEach(packageInfo.abis, id: \.self) { abi in
          HStack(spacing: 6) {
            Image(systemName: "cpu")
              .font(.caption)
              .foregroundStyle(.tint)
            Text(abi)
              .font(.callout.monospaced())
              .lineLimit(1)
          }
          .padding(.horizontal, 10)
          .padding(.vertical, 5)
          .background(.tint.opacity(0.1), in: Capsule())
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    }
  }
}

private struct InfoLabel: View {
  let title: String

  init(_ title: String) {
    self.title = title
  }

  var body: some View {
    Text(title)
      .font(.callout)
      .foregroundStyle(.secondary)
      .frame(width: 72, alignment: .leading)
  }
}

private struct FlowLayout: Layout {
  var spacing: CGFloat = 8

  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    let maximumWidth = proposal.width ?? .infinity
    var rowWidth: CGFloat = 0
    var rowHeight: CGFloat = 0
    var totalHeight: CGFloat = 0
    var widestRow: CGFloat = 0

    for subview in subviews {
      let size = subview.sizeThatFits(.unspecified)
      if rowWidth > 0 && rowWidth + spacing + size.width > maximumWidth {
        widestRow = max(widestRow, rowWidth)
        totalHeight += rowHeight + spacing
        rowWidth = 0
        rowHeight = 0
      }
      rowWidth = rowWidth == 0 ? size.width : rowWidth + spacing + size.width
      rowHeight = max(rowHeight, size.height)
    }
    widestRow = max(widestRow, rowWidth)
    totalHeight += rowHeight
    return CGSize(width: min(widestRow, maximumWidth), height: totalHeight)
  }

  func placeSubviews(
    in bounds: CGRect,
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) {
    var x = bounds.minX
    var y = bounds.minY
    var rowHeight: CGFloat = 0
    for subview in subviews {
      let size = subview.sizeThatFits(.unspecified)
      if x > bounds.minX && x + size.width > bounds.maxX {
        x = bounds.minX
        y += rowHeight + spacing
        rowHeight = 0
      }
      subview.place(
        at: CGPoint(x: x, y: y),
        anchor: .topLeading,
        proposal: ProposedViewSize(size)
      )
      x += size.width + spacing
      rowHeight = max(rowHeight, size.height)
    }
  }
}
