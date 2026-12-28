import Metal
import XCTest

@testable import MerosPictureTools

/// Runs in the simulator or on a Mac, with the Rust library (the crate's
/// `capi` feature) linked into the test bundle.
final class MerosPictureToolsTests: XCTestCase {
    func testUniformsAreTheCrates() {
        var p = PictureToolsParams()
        p.zebras = [.init(level: 0.95)]
        p.zebraStyle = .animated(stripePx: 8, speedPxPerS: 40)
        let u = PictureToolsRenderer.uniforms(p, width: 640, height: 360, time: 2)
        XCTAssertEqual(u.count, 65)
        XCTAssertEqual(Array(u[0..<3]), [640, 360, 2])
    }

    func testIdentityAnimationAndDefaultsAreTheCrates() throws {
        var p = PictureToolsParams()
        XCTAssertTrue(p.isIdentity)
        p.peaking = .init(threshold: 0)
        XCTAssertTrue(p.isIdentity)
        p.peaking = .init(threshold: 0.1)
        XCTAssertFalse(p.isIdentity)
        p.zebraStyle = .animated(stripePx: 8, speedPxPerS: 40)
        XCTAssertFalse(p.animates)
        p.zebras = [.init(level: 0.9)]
        XCTAssertTrue(p.animates)
        p.zebraStyle = .still(stripePx: 8)
        XCTAssertFalse(p.animates)
        let peaking = try JSONDecoder().decode(PictureToolsParams.Peaking.self, from: Data(#"{"threshold":0.12}"#.utf8))
        XCTAssertEqual(peaking, .init(threshold: 0.12, color: [1, 0, 0]))
    }

    func testThePeakingStepComesLastAndDefaultsTo1() throws {
        var p = PictureToolsParams()
        XCTAssertEqual(PictureToolsRenderer.uniforms(p, width: 1, height: 1, time: 0).last, 1)
        p.peakingStep = 2.5
        XCTAssertEqual(PictureToolsRenderer.uniforms(p, width: 1, height: 1, time: 0).last, 2.5)
        XCTAssertEqual(try JSONDecoder().decode(PictureToolsParams.self, from: JSONEncoder().encode(p)), p)
    }

    func testScopesThroughTheABI() {
        let px = [UInt8](repeating: 128, count: 64 * 36 * 4)
        let frame = px.withUnsafeBytes { ScopeFrame.compute(.waveform, format: .rgba, pixels: $0, width: 64, height: 36, stride: 256) }
        XCTAssertEqual(frame?.width, 256)
        XCTAssertEqual(frame?.height, 256)
    }

    /// The Metal shader over a solid picture with no tools gives the
    /// picture back, with no LUT texture of its own bound.
    func testTheMetalShaderDrawsThePicture() throws {
        let device = try XCTUnwrap(MTLCreateSystemDefaultDevice(), "this test needs a Metal device")
        let queue = try XCTUnwrap(device.makeCommandQueue())
        let renderer = try PictureToolsRenderer(device: device, pixelFormat: .rgba8Unorm)
        let (w, h) = (32, 16)
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: w, height: h, mipmapped: false)
        d.usage = [.shaderRead, .renderTarget]
        let input = device.makeTexture(descriptor: d)!
        let pixels: [UInt8] = (0..<(w * h * 4)).map { $0 % 4 == 3 ? 255 : 100 }
        input.replace(region: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0, withBytes: pixels, bytesPerRow: w * 4)
        let output = device.makeTexture(descriptor: d)!
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = output
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .store
        let buffer = queue.makeCommandBuffer()!
        let encoder = buffer.makeRenderCommandEncoder(descriptor: pass)!
        renderer.encode(into: encoder, input: input, params: PictureToolsParams(), width: w, height: h)
        encoder.endEncoding()
        buffer.commit()
        buffer.waitUntilCompleted()
        var out = [UInt8](repeating: 0, count: w * h * 4)
        output.getBytes(&out, bytesPerRow: w * 4, from: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0)
        XCTAssertEqual(Array(out[0..<4]), [100, 100, 100, 255])
    }

    /// The parade's tints and their rounding are the Flutter package's.
    func testTheTraceIsTintedPerPanel() {
        let parade = ScopeFrame(kind: .parade, width: 3, height: 1, data: [230, 255, 0])
        XCTAssertEqual(parade.tracePixels(), [230, 73, 73, 230, 105, 240, 174, 255, 0, 0, 0, 0])
        let waveform = ScopeFrame(kind: .waveform, width: 1, height: 1, data: [120])
        XCTAssertEqual(waveform.tracePixels(), [109, 109, 109, 120])
        XCTAssertNil(ScopeFrame(kind: .histogram, width: 1, height: 4, data: [0, 0, 0, 0]).tracePixels())
    }

    /// The vectorscope targets are the Rust crate's for every luma.
    func testTheVectorscopeTargetsAreTheCrates() throws {
        struct Target: Decodable {
            let cb: Double
            let cr: Double
        }
        struct Marks: Decodable { let targets: [Target] }
        struct Graticule: Decodable {
            let luma: PictureToolsParams.LumaWeights
            let gain: Double
            let graticule: Marks
        }
        struct All: Decodable { let graticules: [Graticule] }
        let file = try XCTUnwrap(Bundle.module.url(forResource: "graticule", withExtension: "json"))
        for g in try JSONDecoder().decode(All.self, from: Data(contentsOf: file)).graticules {
            let targets = ScopeView.targets(luma: g.luma, gain: CGFloat(g.gain))
            XCTAssertEqual(targets.count, g.graticule.targets.count)
            for (have, want) in zip(targets, g.graticule.targets) {
                XCTAssertEqual(Double(have.cb), want.cb, accuracy: 1e-6)
                XCTAssertEqual(Double(have.cr), want.cr, accuracy: 1e-6)
            }
        }
    }

    private struct Cases: Decodable {
        struct Atlas: Decodable {
            let w: Int
            let h: Int
            let px: Data
        }
        struct Case: Decodable {
            let name: String
            let params: PictureToolsParams
            let time: Float
            let floats: [Float]
            let lut: Atlas?
            let expected: Data
        }
        let w: Int
        let h: Int
        let image: Data
        let cases: [Case]
    }

    /// A picture enlarged 4 times marks the original's edges with a step
    /// of 4.
    func testAnEnlargedPictureMarksTheOriginalsEdges() throws {
        let device = try XCTUnwrap(MTLCreateSystemDefaultDevice(), "this test needs a Metal device")
        let queue = try XCTUnwrap(device.makeCommandQueue())
        let file = try XCTUnwrap(Bundle.module.url(forResource: "shader_cases", withExtension: "json"))
        let data = try JSONDecoder().decode(Cases.self, from: Data(contentsOf: file))
        let c = try XCTUnwrap(data.cases.first { $0.name == "peaking" })
        let (w, h) = (data.w * 4, data.h * 4)
        func enlarged(_ picture: Data) -> [UInt8] {
            let px = [UInt8](picture)
            return (0..<(w * h * 4)).map { i in
                let (x, y) = (i / 4 % w, i / 4 / w)
                return px[(y / 4 * data.w + x / 4) * 4 + i % 4]
            }
        }
        let renderer = try PictureToolsRenderer(device: device, pixelFormat: .rgba8Unorm)
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: w, height: h, mipmapped: false)
        d.usage = [.shaderRead, .renderTarget]
        let input = try XCTUnwrap(device.makeTexture(descriptor: d))
        input.replace(region: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0, withBytes: enlarged(data.image), bytesPerRow: w * 4)
        let output = try XCTUnwrap(device.makeTexture(descriptor: d))
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = output
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .store
        let buffer = try XCTUnwrap(queue.makeCommandBuffer())
        let encoder = try XCTUnwrap(buffer.makeRenderCommandEncoder(descriptor: pass))
        var params = c.params
        params.peakingStep = 4
        renderer.encode(into: encoder, input: input, params: params, width: w, height: h)
        encoder.endEncoding()
        buffer.commit()
        buffer.waitUntilCompleted()
        var out = [UInt8](repeating: 0, count: w * h * 4)
        output.getBytes(&out, bytesPerRow: w * 4, from: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0)
        let want = enlarged(c.expected)
        let worst = out.indices.filter { $0 % 4 != 3 }.map { abs(Int(out[$0]) - Int(want[$0])) }.max() ?? 0
        XCTAssertLessThanOrEqual(worst, 2)
    }

    /// The Metal shader against the Rust CPU reference (`apply_cpu`), on
    /// the case set every dialect shares: within ±2 code values.
    func testTheMetalShaderMatchesTheCPUReference() throws {
        let device = try XCTUnwrap(MTLCreateSystemDefaultDevice(), "this test needs a Metal device")
        let queue = try XCTUnwrap(device.makeCommandQueue())
        let file = try XCTUnwrap(Bundle.module.url(forResource: "shader_cases", withExtension: "json"))
        let data = try JSONDecoder().decode(Cases.self, from: Data(contentsOf: file))
        let renderer = try PictureToolsRenderer(device: device, pixelFormat: .rgba8Unorm)
        let (w, h) = (data.w, data.h)
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: w, height: h, mipmapped: false)
        d.usage = [.shaderRead, .renderTarget]
        let input = try XCTUnwrap(device.makeTexture(descriptor: d))
        input.replace(region: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0, withBytes: [UInt8](data.image), bytesPerRow: w * 4)
        XCTAssertFalse(data.cases.isEmpty)
        for c in data.cases {
            let lut = try c.lut.map { try PictureToolsLUT(device: device, atlas: [UInt8]($0.px), width: $0.w, height: $0.h) }
            let floats = PictureToolsRenderer.uniforms(c.params, width: Float(w), height: Float(h), lutSize: lut?.size ?? 33, time: c.time)
            XCTAssertEqual(floats, c.floats, c.name)
            let output = try XCTUnwrap(device.makeTexture(descriptor: d))
            let pass = MTLRenderPassDescriptor()
            pass.colorAttachments[0].texture = output
            pass.colorAttachments[0].loadAction = .clear
            pass.colorAttachments[0].storeAction = .store
            let buffer = try XCTUnwrap(queue.makeCommandBuffer())
            let encoder = try XCTUnwrap(buffer.makeRenderCommandEncoder(descriptor: pass))
            renderer.encode(into: encoder, input: input, params: c.params, lut: lut, width: w, height: h, time: c.time)
            encoder.endEncoding()
            buffer.commit()
            buffer.waitUntilCompleted()
            var out = [UInt8](repeating: 0, count: w * h * 4)
            output.getBytes(&out, bytesPerRow: w * 4, from: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0)
            let want = [UInt8](c.expected)
            let worst = out.indices.filter { $0 % 4 != 3 }.map { abs(Int(out[$0]) - Int(want[$0])) }.max() ?? 0
            XCTAssertLessThanOrEqual(worst, 2, c.name)
        }
    }
}
