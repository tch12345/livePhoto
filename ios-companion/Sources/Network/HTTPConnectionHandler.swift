import Foundation
import Network

/// Handles a single incoming TCP/HTTP 1.1 connection for `LocalHTTPServer`.
///
/// Retained by `LocalHTTPServer` until `onClosed` fires, supporting streaming file downloads
/// (256 KB chunks) and streaming uploads to disk (up to 500 MB) without exhausting memory.
final class HTTPConnectionHandler: @unchecked Sendable {
    private let connection: NWConnection
    private let queue: DispatchQueue
    private let config: LocalServerConfig
    private let onClosed: (HTTPConnectionHandler) -> Void

    private var headerBuffer = Data()
    private var headersParsed = false
    private var method = ""
    private var rawPath = ""
    private var headers: [String: String] = [:]
    private var contentLength = 0
    private var bodyReceived = 0
    private var uploadTempURL: URL?
    private var uploadFileHandle: FileHandle?
    private var finished = false
    private var didNotifyClosed = false

    private static let maxHeaderBytes = 32 * 1024
    private static let maxUploadBytes = 500 * 1024 * 1024 // 500 MB
    private static let crlf2 = Data([0x0D, 0x0A, 0x0D, 0x0A])

    init(
        connection: NWConnection,
        queue: DispatchQueue,
        config: LocalServerConfig,
        onClosed: @escaping (HTTPConnectionHandler) -> Void
    ) {
        self.connection = connection
        self.queue = queue
        self.config = config
        self.onClosed = onClosed
    }

    // MARK: Lifecycle

    func start() {
        connection.stateUpdateHandler = { [weak self] state in
            if case .failed = state {
                self?.closeAndRelease()
            } else if case .cancelled = state {
                self?.closeAndRelease()
            }
        }
        connection.start(queue: queue)
        receiveNextChunk()
    }

    func forceClose() {
        finished = true
        closeAndRelease()
    }

    private func closeAndRelease() {
        cleanupUploadFile()
        if !didNotifyClosed {
            didNotifyClosed = true
            connection.cancel()
            onClosed(self)
        }
    }

    // MARK: Receive & HTTP Framing

    private func receiveNextChunk() {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { [weak self] data, _, isComplete, error in
            guard let self, !self.finished else { return }

            if let data, !data.isEmpty {
                self.processIncomingBytes(data)
            }
            if self.finished { return }

            if let error {
                _ = error
                self.closeAndRelease()
                return
            }

            if isComplete {
                if self.headersParsed && self.method == "POST" && self.bodyReceived >= self.contentLength {
                    self.finishUploadRequest()
                } else {
                    self.closeAndRelease()
                }
                return
            }

            self.receiveNextChunk()
        }
    }

    private func processIncomingBytes(_ chunk: Data) {
        if !headersParsed {
            headerBuffer.append(chunk)
            if let range = headerBuffer.range(of: Self.crlf2) {
                let headData = headerBuffer.subdata(in: headerBuffer.startIndex..<range.lowerBound)
                let leftover = headerBuffer.subdata(in: range.upperBound..<headerBuffer.endIndex)
                headerBuffer.removeAll(keepingCapacity: false)
                guard parseHead(headData) else {
                    sendSimpleResponse(status: "400 Bad Request", contentType: "text/plain; charset=utf-8", body: Data("Bad Request".utf8))
                    return
                }
                headersParsed = true

                if method == "POST" {
                    guard prepareUploadReceive() else { return }
                    if let expect = headers["expect"], expect.lowercased().contains("100-continue") {
                        connection.send(content: Data("HTTP/1.1 100 Continue\r\n\r\n".utf8), completion: .idempotent)
                    }
                    if !leftover.isEmpty {
                        appendBodyChunk(leftover)
                    }
                    if bodyReceived >= contentLength {
                        finishUploadRequest()
                    }
                } else {
                    handleNonPostRequest()
                }
            } else if headerBuffer.count > Self.maxHeaderBytes {
                sendSimpleResponse(
                    status: "431 Request Header Fields Too Large",
                    contentType: "text/plain; charset=utf-8",
                    body: Data("Headers too large".utf8)
                )
            }
        } else if method == "POST" {
            appendBodyChunk(chunk)
            if bodyReceived >= contentLength {
                finishUploadRequest()
            }
        }
    }

    private func parseHead(_ headData: Data) -> Bool {
        let headText = String(decoding: headData, as: UTF8.self)
        let lines = headText.components(separatedBy: "\r\n")
        guard let requestLine = lines.first else { return false }
        let parts = requestLine.split(separator: " ", omittingEmptySubsequences: true)
        guard parts.count >= 2 else { return false }
        method = String(parts[0]).uppercased()
        let fullTarget = String(parts[1])
        if let qIdx = fullTarget.firstIndex(of: "?") {
            rawPath = String(fullTarget[..<qIdx])
        } else {
            rawPath = fullTarget
        }

        for line in lines.dropFirst() {
            guard let colon = line.firstIndex(of: ":") else { continue }
            let key = line[..<colon].trimmingCharacters(in: .whitespaces).lowercased()
            let value = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
            headers[key] = value
        }
        return true
    }

    // MARK: Route Dispatch (GET / HEAD)

    private func handleNonPostRequest() {
        finished = true
        guard method == "GET" || method == "HEAD" else {
            sendSimpleResponse(status: "405 Method Not Allowed", contentType: "text/plain; charset=utf-8", body: Data("Method Not Allowed".utf8))
            return
        }

        let tokenPrefix = "/\(config.token)"
        if rawPath == tokenPrefix {
            let redirect = "HTTP/1.1 302 Found\r\nLocation: \(tokenPrefix)/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            sendAndClose(Data(redirect.utf8))
            return
        }

        switch config.mode {
        case .serveToAndroid:
            if rawPath == "\(tokenPrefix)/" {
                let html = BridgeHTMLTemplates.androidDownloadPageHTML(filename: config.androidFilename)
                sendSimpleResponse(status: "200 OK", contentType: "text/html; charset=utf-8", body: Data(html.utf8), headOnly: method == "HEAD")
            } else if rawPath == "\(tokenPrefix)/photo" {
                if let preview = config.previewJPEGData {
                    sendSimpleResponse(status: "200 OK", contentType: "image/jpeg", body: preview, headOnly: method == "HEAD")
                } else {
                    sendSimpleResponse(status: "404 Not Found", contentType: "text/plain; charset=utf-8", body: Data("No preview".utf8))
                }
            } else if rawPath == "\(tokenPrefix)/android.jpg" {
                guard let fileURL = config.androidFileURL,
                      let attrs = try? FileManager.default.attributesOfItem(atPath: fileURL.path),
                      let fileSize = (attrs[.size] as? NSNumber)?.intValue,
                      fileSize > 0 else {
                    sendSimpleResponse(status: "404 Not Found", contentType: "text/plain; charset=utf-8", body: Data("File unavailable".utf8))
                    return
                }
                let safeFilename = BridgeHTMLTemplates.sanitizeFilename(config.androidFilename, fallback: "MVIMG_LivePhoto.jpg")
                let headerStr =
                    "HTTP/1.1 200 OK\r\n" +
                    "Content-Type: image/jpeg\r\n" +
                    "Content-Length: \(fileSize)\r\n" +
                    "Content-Disposition: attachment; filename=\"\(safeFilename)\"\r\n" +
                    "Cache-Control: no-store\r\n" +
                    "Connection: close\r\n\r\n"
                if method == "HEAD" {
                    sendAndClose(Data(headerStr.utf8))
                } else {
                    config.onAndroidDownload()
                    sendFileResponse(headers: Data(headerStr.utf8), fileURL: fileURL)
                }
            } else {
                sendSimpleResponse(status: "404 Not Found", contentType: "text/plain; charset=utf-8", body: Data("Not Found".utf8))
            }

        case .receiveFromAndroid:
            if rawPath == "\(tokenPrefix)/" {
                let html = BridgeHTMLTemplates.androidUploadPageHTML()
                sendSimpleResponse(status: "200 OK", contentType: "text/html; charset=utf-8", body: Data(html.utf8), headOnly: method == "HEAD")
            } else {
                sendSimpleResponse(status: "404 Not Found", contentType: "text/plain; charset=utf-8", body: Data("Not Found".utf8))
            }
        }
    }

    // MARK: Upload Streaming (POST)

    private func prepareUploadReceive() -> Bool {
        let expectedPath = "/\(config.token)/upload"
        guard config.mode == .receiveFromAndroid, rawPath == expectedPath else {
            finished = true
            sendSimpleResponse(status: "404 Not Found", contentType: "text/plain; charset=utf-8", body: Data("Not Found".utf8))
            return false
        }
        guard let lenStr = headers["content-length"], let len = Int(lenStr), len > 0 else {
            finished = true
            sendSimpleResponse(
                status: "411 Length Required",
                contentType: "application/json; charset=utf-8",
                body: Data("{\"ok\":false,\"error\":\"Missing Content-Length\"}".utf8)
            )
            return false
        }
        guard len <= Self.maxUploadBytes else {
            finished = true
            sendSimpleResponse(
                status: "413 Payload Too Large",
                contentType: "application/json; charset=utf-8",
                body: Data("{\"ok\":false,\"error\":\"File too large (max 500 MB)\"}".utf8)
            )
            return false
        }
        contentLength = len
        let tempURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("lp-rx-\(UUID().uuidString).bin")
        FileManager.default.createFile(atPath: tempURL.path, contents: nil)
        guard let handle = try? FileHandle(forWritingTo: tempURL) else {
            finished = true
            sendSimpleResponse(
                status: "500 Internal Server Error",
                contentType: "application/json; charset=utf-8",
                body: Data("{\"ok\":false,\"error\":\"Storage error\"}".utf8)
            )
            return false
        }
        uploadTempURL = tempURL
        uploadFileHandle = handle
        return true
    }

    private func appendBodyChunk(_ chunk: Data) {
        let remaining = contentLength - bodyReceived
        guard remaining > 0 else { return }
        let slice = chunk.count > remaining ? chunk.prefix(remaining) : chunk
        do {
            try uploadFileHandle?.write(contentsOf: slice)
            bodyReceived += slice.count
        } catch {
            finished = true
            cleanupUploadFile()
            sendSimpleResponse(
                status: "500 Internal Server Error",
                contentType: "application/json; charset=utf-8",
                body: Data("{\"ok\":false,\"error\":\"Disk write failed\"}".utf8)
            )
        }
    }

    private func finishUploadRequest() {
        finished = true
        try? uploadFileHandle?.close()
        uploadFileHandle = nil

        guard let tempURL = uploadTempURL else {
            sendSimpleResponse(
                status: "500 Internal Server Error",
                contentType: "application/json; charset=utf-8",
                body: Data("{\"ok\":false,\"error\":\"Missing upload file\"}".utf8)
            )
            return
        }
        uploadTempURL = nil

        let rawHeaderName = headers["x-filename"]?.removingPercentEncoding ?? "MVIMG_Upload.jpg"
        let cleanName = BridgeHTMLTemplates.sanitizeFilename(rawHeaderName, fallback: "MVIMG_Upload.jpg")
        let callback = config.onAndroidUpload

        Task.detached(priority: .userInitiated) { [weak self] in
            defer { try? FileManager.default.removeItem(at: tempURL) }
            let (ok, message) = await callback(tempURL, cleanName)
            guard let self else { return }
            let jsonBody = BridgeHTMLTemplates.makeJSONResult(ok: ok, message: message)
            let status = ok ? "200 OK" : "422 Unprocessable Entity"
            self.queue.async {
                self.sendSimpleResponse(status: status, contentType: "application/json; charset=utf-8", body: jsonBody)
            }
        }
    }

    private func cleanupUploadFile() {
        try? uploadFileHandle?.close()
        uploadFileHandle = nil
        if let url = uploadTempURL {
            try? FileManager.default.removeItem(at: url)
            uploadTempURL = nil
        }
    }

    // MARK: Response Writers

    private func sendSimpleResponse(status: String, contentType: String, body: Data, headOnly: Bool = false) {
        let headerStr =
            "HTTP/1.1 \(status)\r\n" +
            "Content-Type: \(contentType)\r\n" +
            "Content-Length: \(body.count)\r\n" +
            "Cache-Control: no-store\r\n" +
            "Connection: close\r\n\r\n"
        var payload = Data(headerStr.utf8)
        if !headOnly {
            payload.append(body)
        }
        sendAndClose(payload)
    }

    private func sendAndClose(_ data: Data) {
        connection.send(content: data, completion: .contentProcessed { [weak self] _ in
            self?.closeAndRelease()
        })
    }

    private func sendFileResponse(headers: Data, fileURL: URL) {
        guard let handle = try? FileHandle(forReadingFrom: fileURL) else {
            sendSimpleResponse(status: "500 Internal Server Error", contentType: "text/plain; charset=utf-8", body: Data("Could not read file".utf8))
            return
        }
        connection.send(content: headers, completion: .contentProcessed { [weak self] error in
            guard let self else {
                try? handle.close()
                return
            }
            if error != nil {
                try? handle.close()
                self.closeAndRelease()
                return
            }
            self.streamNextFileChunk(handle: handle)
        })
    }

    private func streamNextFileChunk(handle: FileHandle) {
        let chunkSize = 256 * 1024
        let chunk: Data?
        do {
            chunk = try handle.read(upToCount: chunkSize)
        } catch {
            try? handle.close()
            closeAndRelease()
            return
        }
        guard let data = chunk, !data.isEmpty else {
            try? handle.close()
            closeAndRelease()
            return
        }
        connection.send(content: data, completion: .contentProcessed { [weak self] error in
            guard let self else {
                try? handle.close()
                return
            }
            if error != nil {
                try? handle.close()
                self.closeAndRelease()
                return
            }
            self.streamNextFileChunk(handle: handle)
        })
    }
}
