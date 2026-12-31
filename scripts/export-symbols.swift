// Writes the SF Symbols outlines used by Icon.tsx. Run: pnpm symbols
import AppKit

struct SymbolExport {
    let glyphName: String
    let symbolName: String
    let canvas: CGFloat
    let pointSize: CGFloat
    let weight: NSFont.Weight
}

enum SymbolExportError: Error {
    case unknownSymbol(String)
    case missingOutline(String)
}

let symbolExports: [SymbolExport] = [
    SymbolExport(glyphName: "intercept", symbolName: "pause.circle", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "interceptSolid", symbolName: "pause.circle.fill", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "interceptLarge", symbolName: "pause.circle.fill", canvas: 40, pointSize: 36, weight: .regular),
    SymbolExport(glyphName: "history", symbolName: "clock", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "historySolid", symbolName: "clock.fill", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "historyLarge", symbolName: "clock.fill", canvas: 40, pointSize: 36, weight: .regular),
    SymbolExport(glyphName: "repeater", symbolName: "repeat.circle", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "repeaterSolid", symbolName: "repeat.circle.fill", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "repeaterLarge", symbolName: "repeat.circle.fill", canvas: 40, pointSize: 36, weight: .regular),
    SymbolExport(glyphName: "rules", symbolName: "switch.2", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "rulesLarge", symbolName: "switch.2", canvas: 40, pointSize: 36, weight: .regular),
    SymbolExport(glyphName: "settings", symbolName: "gearshape", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "settingsSolid", symbolName: "gearshape.fill", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "filter", symbolName: "line.3.horizontal.decrease", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "ellipsis", symbolName: "ellipsis", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "plus", symbolName: "plus", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "play", symbolName: "play.fill", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "pause", symbolName: "pause.fill", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "back", symbolName: "chevron.left", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "forward", symbolName: "chevron.right", canvas: 20, pointSize: 17, weight: .regular),
    SymbolExport(glyphName: "plusSmall", symbolName: "plus", canvas: 16, pointSize: 13, weight: .regular),
    SymbolExport(glyphName: "minus", symbolName: "minus", canvas: 16, pointSize: 13, weight: .regular),
    SymbolExport(glyphName: "search", symbolName: "magnifyingglass", canvas: 16, pointSize: 13, weight: .regular),
    SymbolExport(glyphName: "clear", symbolName: "xmark.circle.fill", canvas: 16, pointSize: 13, weight: .regular),
    SymbolExport(glyphName: "close", symbolName: "xmark", canvas: 12, pointSize: 11, weight: .medium),
    SymbolExport(glyphName: "pencil", symbolName: "pencil", canvas: 12, pointSize: 12, weight: .bold),
    SymbolExport(glyphName: "check", symbolName: "checkmark", canvas: 12, pointSize: 11, weight: .semibold),
    SymbolExport(glyphName: "chevronRight", symbolName: "chevron.right", canvas: 12, pointSize: 10, weight: .semibold),
    SymbolExport(glyphName: "chevronsUpDown", symbolName: "chevron.up.chevron.down", canvas: 12, pointSize: 10, weight: .medium),
]

// AppKit has no public vector export for symbols, so this development script reads the private outline.
func loadOutline(for export: SymbolExport) throws -> CGPath {
    let configuration = NSImage.SymbolConfiguration(
        pointSize: export.pointSize,
        weight: export.weight,
        scale: .medium
    )
    guard
        let symbolImage = NSImage(systemSymbolName: export.symbolName, accessibilityDescription: nil),
        let configuredImage = symbolImage.withSymbolConfiguration(configuration),
        let representation = configuredImage.representations.first
    else {
        throw SymbolExportError.unknownSymbol(export.symbolName)
    }

    let glyphSelector = NSSelectorFromString("vectorGlyph")
    let pathSelector = NSSelectorFromString("CGPath")
    guard
        representation.responds(to: glyphSelector),
        let vectorGlyph = representation.perform(glyphSelector)?.takeUnretainedValue(),
        vectorGlyph.responds(to: pathSelector),
        let outline = vectorGlyph.perform(pathSelector)?.takeUnretainedValue(),
        CFGetTypeID(outline) == CGPath.typeID
    else {
        throw SymbolExportError.missingOutline(export.symbolName)
    }
    let symbolOutline = outline as! CGPath
    if symbolsWithFilledMarks.contains(export.symbolName) {
        return cutMarkOutOfCircle(symbolOutline)
    }
    return symbolOutline
}

// These symbols store their mark as a second filled shape, which would vanish into the circle.
let symbolsWithFilledMarks: Set<String> = ["xmark.circle.fill", "repeat.circle.fill"]

func cutMarkOutOfCircle(_ outline: CGPath) -> CGPath {
    let subpaths = splitSubpaths(of: outline)
    guard let circle = subpaths.max(by: { $0.boundingBoxOfPath.width < $1.boundingBoxOfPath.width }) else {
        return outline
    }
    var remainingShape = circle
    for subpath in subpaths where subpath !== circle {
        remainingShape = remainingShape.subtracting(subpath)
    }
    return remainingShape
}

func splitSubpaths(of outline: CGPath) -> [CGPath] {
    var subpaths: [CGMutablePath] = []
    outline.applyWithBlock { elementPointer in
        let element = elementPointer.pointee
        let points = element.points
        switch element.type {
        case .moveToPoint:
            let subpath = CGMutablePath()
            subpath.move(to: points[0])
            subpaths.append(subpath)
        case .addLineToPoint:
            subpaths.last?.addLine(to: points[0])
        case .addQuadCurveToPoint:
            subpaths.last?.addQuadCurve(to: points[1], control: points[0])
        case .addCurveToPoint:
            subpaths.last?.addCurve(to: points[2], control1: points[0], control2: points[1])
        case .closeSubpath:
            subpaths.last?.closeSubpath()
        @unknown default:
            break
        }
    }
    return subpaths
}

func formatNumber(_ value: CGFloat) -> String {
    let rounded = (value * 100).rounded() / 100
    return String(format: "%g", rounded == 0 ? 0 : rounded)
}

func formatPoint(_ point: CGPoint) -> String {
    return "\(formatNumber(point.x)) \(formatNumber(point.y))"
}

// Whole-pixel origins put the leading and top edges where AppKit draws them on a 1x display.
func centeredOrigin(canvas: CGFloat, length: CGFloat) -> CGFloat {
    return ((canvas - length) / 2).rounded()
}

func svgPathData(for outline: CGPath, canvas: CGFloat) -> String {
    let bounds = outline.boundingBoxOfPath
    let left = centeredOrigin(canvas: canvas, length: bounds.width)
    let top = centeredOrigin(canvas: canvas, length: bounds.height)

    func convert(_ point: CGPoint) -> CGPoint {
        return CGPoint(x: point.x - bounds.minX + left, y: point.y - bounds.minY + top)
    }

    var pathData = ""
    outline.applyWithBlock { elementPointer in
        let element = elementPointer.pointee
        let points = element.points
        switch element.type {
        case .moveToPoint:
            pathData += "M\(formatPoint(convert(points[0])))"
        case .addLineToPoint:
            pathData += "L\(formatPoint(convert(points[0])))"
        case .addQuadCurveToPoint:
            pathData += "Q\(formatPoint(convert(points[0]))) \(formatPoint(convert(points[1])))"
        case .addCurveToPoint:
            pathData += "C\(formatPoint(convert(points[0]))) \(formatPoint(convert(points[1]))) \(formatPoint(convert(points[2])))"
        case .closeSubpath:
            pathData += "Z"
        @unknown default:
            break
        }
    }
    return pathData
}

var output = "// Generated by scripts/export-symbols.swift. Do not edit by hand.\n"
output += "export const SYMBOL_OUTLINES = {\n"
for export in symbolExports {
    let outline = try loadOutline(for: export)
    let pathData = svgPathData(for: outline, canvas: export.canvas)
    output += "  // \(export.symbolName)\n"
    output += "  \(export.glyphName): {\n"
    output += "    canvas: \(Int(export.canvas)),\n"
    output += "    pathData:\n      \"\(pathData)\",\n"
    output += "  },\n"
}
output += "} as const;\n"
try output.write(toFile: CommandLine.arguments[1], atomically: true, encoding: .utf8)
