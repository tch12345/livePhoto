import Foundation

/// Native Apple localization helper backed by `en.lproj` and `zh-Hans.lproj` string tables.
enum L10n {
    static func tr(_ key: String) -> String {
        NSLocalizedString(key, tableName: nil, bundle: .main, value: key, comment: "")
    }

    static func tr(_ key: String, _ args: CVarArg...) -> String {
        let format = tr(key)
        // No locale: it would write a video size as "1,080×1,920".
        return String(format: format, arguments: args)
    }
}
