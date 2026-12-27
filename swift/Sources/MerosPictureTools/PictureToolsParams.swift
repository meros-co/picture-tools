import Foundation

/// Everything the tools do to a picture: the Rust crate's
/// `PictureToolsParams`, in its JSON form.
public struct PictureToolsParams: Codable, Equatable {
    public enum Range: String, Codable { case full, limited }
    public enum LumaWeights: String, Codable {
        case bt709, bt601, bt2020

        /// R, G and B's weights in the luma.
        public var weights: (Double, Double, Double) {
            switch self {
            case .bt709: return (0.2126, 0.7152, 0.0722)
            case .bt601: return (0.299, 0.587, 0.114)
            case .bt2020: return (0.2627, 0.6780, 0.0593)
            }
        }

        /// What B − Y and R − Y are divided by for Cb and Cr.
        public var chromaDivisors: (cb: Double, cr: Double) {
            switch self {
            case .bt709: return (1.8556, 1.5748)
            case .bt601: return (1.772, 1.402)
            case .bt2020: return (1.8814, 1.4746)
            }
        }
    }
    public enum FalseColorOutside: String, Codable { case picture, grayscale }

    public struct FalseColorBand: Codable, Equatable {
        public var lo: Float
        public var hi: Float
        public var rgb: [Float]
        public init(_ lo: Float, _ hi: Float, _ rgb: [Float]) {
            self.lo = lo
            self.hi = hi
            self.rgb = rgb
        }
    }

    public struct FalseColor: Codable, Equatable {
        public var bands: [FalseColorBand]
        public var outside: FalseColorOutside
        public init(bands: [FalseColorBand], outside: FalseColorOutside = .picture) {
            self.bands = bands
            self.outside = outside
        }
    }

    public struct Zebra: Codable, Equatable {
        public var level: Float
        public var band: Float?
        public init(level: Float, band: Float? = nil) {
            self.level = level
            self.band = band
        }
    }

    /// Still black-and-white stripes, or dark stripes moving along the
    /// diagonal.
    public enum ZebraStyle: Codable, Equatable {
        case still(stripePx: Float)
        case animated(stripePx: Float, speedPxPerS: Float)

        enum CodingKeys: String, CodingKey { case style, stripe_px, speed_px_per_s }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            let stripe = try c.decodeIfPresent(Float.self, forKey: .stripe_px) ?? 8
            if try c.decode(String.self, forKey: .style) == "animated" {
                self = .animated(stripePx: stripe, speedPxPerS: try c.decodeIfPresent(Float.self, forKey: .speed_px_per_s) ?? 40)
            } else {
                self = .still(stripePx: stripe)
            }
        }

        public func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: CodingKeys.self)
            switch self {
            case .still(let stripe):
                try c.encode("static", forKey: .style)
                try c.encode(stripe, forKey: .stripe_px)
            case .animated(let stripe, let speed):
                try c.encode("animated", forKey: .style)
                try c.encode(stripe, forKey: .stripe_px)
                try c.encode(speed, forKey: .speed_px_per_s)
            }
        }
    }

    public struct Peaking: Codable, Equatable {
        public var threshold: Float
        public var color: [Float]
        /// Red, for JSON that names no color too.
        public static let defaultColor: [Float] = [1, 0, 0]

        public init(threshold: Float, color: [Float] = Peaking.defaultColor) {
            self.threshold = threshold
            self.color = color
        }

        enum CodingKeys: String, CodingKey { case threshold, color }

        public init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            threshold = try c.decode(Float.self, forKey: .threshold)
            color = try c.decodeIfPresent([Float].self, forKey: .color) ?? Self.defaultColor
        }
    }

    public var range: Range = .full
    public var luma: LumaWeights = .bt709
    public var lut: Bool = false
    public var falseColor: FalseColor?
    public var zebras: [Zebra] = []
    public var zebraStyle: ZebraStyle = .still(stripePx: 8)
    public var peaking: Peaking?
    /// How far away, in output pixels, peaking looks for a pixel's four
    /// neighbors. A picture shown enlarged takes its zoom, so that the edges
    /// marked are the original's; 0 or less counts as 1.
    public var peakingStep: Float = 1

    enum CodingKeys: String, CodingKey {
        case range, luma, lut, zebras, peaking
        case falseColor = "false_color"
        case zebraStyle = "zebra_style"
        case peakingStep = "peaking_step"
    }

    public init() {}

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        range = try c.decode(Range.self, forKey: .range)
        luma = try c.decode(LumaWeights.self, forKey: .luma)
        lut = try c.decode(Bool.self, forKey: .lut)
        falseColor = try c.decodeIfPresent(FalseColor.self, forKey: .falseColor)
        zebras = try c.decode([Zebra].self, forKey: .zebras)
        zebraStyle = try c.decode(ZebraStyle.self, forKey: .zebraStyle)
        peaking = try c.decodeIfPresent(Peaking.self, forKey: .peaking)
        // Left out at its default.
        peakingStep = try c.decodeIfPresent(Float.self, forKey: .peakingStep) ?? 1
    }

    /// A camera app's false color.
    public static let falseColorCamera: [FalseColorBand] = [
        .init(-1, 0.025, [0.5, 0.0, 0.6]),
        .init(0.025, 0.10, [0.0, 0.2, 1.0]),
        .init(0.38, 0.42, [0.0, 0.8, 0.2]),
        .init(0.52, 0.56, [1.0, 0.45, 0.7]),
        .init(0.99, 2, [1.0, 0.0, 0.0]),
        .init(0.97, 0.99, [1.0, 0.9, 0.0]),
    ]

    /// A production controller's false color.
    public static let falseColorController: [FalseColorBand] = [
        .init(-1, 0.025, [0.55, 0.0, 0.7]),
        .init(0.025, 0.10, [0.1, 0.25, 1.0]),
        .init(0.38, 0.42, [0.1, 0.8, 0.2]),
        .init(0.52, 0.56, [1.0, 0.55, 0.75]),
        .init(0.97, 0.99, [1.0, 0.95, 0.1]),
        .init(0.99, 2, [1.0, 0.1, 0.1]),
    ]

    /// True when the tools change nothing, so the pass can be skipped:
    /// peaking at a threshold of 0 or less is off too.
    public var isIdentity: Bool { !lut && falseColor == nil && zebras.isEmpty && (peaking?.threshold ?? 0) <= 0 }

    /// True when the output changes with time (animated zebras).
    public var animates: Bool {
        guard case .animated = zebraStyle else { return false }
        return !zebras.isEmpty
    }

    /// The JSON the C ABI takes, with the output size and LUT size added.
    func json(width: Float, height: Float, lutSize: UInt32) -> String {
        guard let data = try? JSONEncoder().encode(self),
              var object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return "{}" }
        object["size"] = [width, height]
        object["lut_size"] = lutSize
        guard let out = try? JSONSerialization.data(withJSONObject: object) else { return "{}" }
        return String(decoding: out, as: UTF8.self)
    }
}
