import Cocoa
import Metal
import QuartzCore

private let vertices = [
    Vertex(position: SIMD2(0.0, 0.75), color: SIMD4(1.0, 0.1, 0.1, 1.0)),
    Vertex(position: SIMD2(-0.7, -0.6), color: SIMD4(0.1, 1.0, 0.2, 1.0)),
    Vertex(position: SIMD2(0.7, -0.6), color: SIMD4(0.1, 0.3, 1.0, 1.0)),
]

private final class Renderer: NSObject, CALayerDelegate {
    private let commandQueue: MTLCommandQueue
    private let pipelineState: MTLRenderPipelineState

    init?(layer: CAMetalLayer) {
        guard let device = layer.device,
            let commandQueue = device.makeCommandQueue(),
            let libraryURL = Bundle.main.url(forResource: "default", withExtension: "metallib")
        else {
            NSLog("Could not initialize Metal")
            return nil
        }

        do {
            let library = try device.makeLibrary(URL: libraryURL)
            let descriptor = MTLRenderPipelineDescriptor()
            descriptor.vertexFunction = library.makeFunction(name: "vertex_main")
            descriptor.fragmentFunction = library.makeFunction(name: "fragment_main")
            descriptor.colorAttachments[0].pixelFormat = layer.pixelFormat

            self.commandQueue = commandQueue
            pipelineState = try device.makeRenderPipelineState(descriptor: descriptor)
        } catch {
            NSLog("Could not create Metal pipeline: \(error)")
            return nil
        }

        super.init()
    }

    func display(_ layer: CALayer) {
        guard let metal = layer as? CAMetalLayer else { return }
        draw(metal, retry: true)
    }

    private func draw(_ metal: CAMetalLayer, retry: Bool) {
        guard !metal.bounds.isEmpty, metal.superlayer != nil else { return }
        let scale = metal.contentsScale
        metal.drawableSize = CGSize(width: metal.bounds.width * scale, height: metal.bounds.height * scale)
        guard let drawable = metal.nextDrawable() else {
            if retry {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
                    self?.draw(metal, retry: false)
                }
            }
            return
        }
        let renderPass = MTLRenderPassDescriptor()
        renderPass.colorAttachments[0].texture = drawable.texture
        renderPass.colorAttachments[0].loadAction = .clear
        renderPass.colorAttachments[0].clearColor = MTLClearColor(red: 0.015, green: 0.02, blue: 0.04, alpha: 1.0)
        renderPass.colorAttachments[0].storeAction = .store
        guard let commandBuffer = commandQueue.makeCommandBuffer(),
            let encoder = commandBuffer.makeRenderCommandEncoder(descriptor: renderPass)
        else {
            return
        }

        commandBuffer.label = "Rainbow Triangle"
        encoder.label = "Triangle Render Pass"
        encoder.setRenderPipelineState(pipelineState)
        vertices.withUnsafeBufferPointer { buffer in
            encoder.setVertexBytes(
                buffer.baseAddress!,
                length: buffer.count * MemoryLayout<Vertex>.stride,
                index: Int(BufferIndexVertices.rawValue)
            )
        }
        encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: vertices.count)
        encoder.endEncoding()

        commandBuffer.present(drawable)
        commandBuffer.commit()
    }
}

private final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private var window: NSWindow?
    private var renderLayer: CALayer?
    private var renderer: Renderer?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let mainMenu = NSMenu()
        NSApp.mainMenu = mainMenu

        let appMenuItem = NSMenuItem()
        mainMenu.addItem(appMenuItem)

        let appMenu = NSMenu()
        appMenuItem.submenu = appMenu
        appMenu.addItem(
            NSMenuItem(
                title: "Quit Triangle",
                action: #selector(NSApplication.terminate(_:)),
                keyEquivalent: "q"
            )
        )

        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1024, height: 768),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.title = "Triangle"
        window.appearance = NSAppearance(named: .darkAqua)
        let windowX = (window.screen!.frame.width - window.frame.width) / 2
        let windowY = (window.screen!.frame.height - window.frame.height) / 2
        window.setFrame(NSMakeRect(windowX, windowY, window.frame.width, window.frame.height), display: true)
        window.minSize = NSSize(width: 480, height: 360)

        guard let device = MTLCreateSystemDefaultDevice() else {
            NSLog("Metal is not supported on this Mac")
            NSApp.terminate(nil)
            return
        }
        var metalVersion = "2 or earlier"
        if #available(macOS 26.0, *), device.supportsFamily(.metal4) {
            metalVersion = "4"
        } else if #available(macOS 13.0, *), device.supportsFamily(.metal3) {
            metalVersion = "3"
        }
        NSLog("Metal version: \(metalVersion), device: \(device.name)")

        let content = window.contentView!
        content.wantsLayer = true
        let layer = CAMetalLayer()
        layer.device = device
        layer.pixelFormat = .bgra8Unorm
        layer.frame = content.bounds
        layer.contentsScale = window.backingScaleFactor
        layer.isOpaque = true
        layer.colorspace = NSColorSpace.sRGB.cgColorSpace
        layer.autoresizingMask = [.layerWidthSizable, .layerHeightSizable]
        layer.needsDisplayOnBoundsChange = true
        guard let renderer = Renderer(layer: layer) else {
            NSApp.terminate(nil)
            return
        }
        layer.delegate = renderer
        content.layer!.addSublayer(layer)
        layer.setNeedsDisplay()

        self.window = window
        renderLayer = layer
        window.delegate = self
        self.renderer = renderer

        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
    }

    func windowDidChangeBackingProperties(_ notification: Notification) {
        guard let window, let renderLayer else { return }
        renderLayer.contentsScale = window.backingScaleFactor
        renderLayer.setNeedsDisplay()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

let app = NSApplication.shared
private let delegate = AppDelegate()
app.delegate = delegate
app.run()
