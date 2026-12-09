import SwiftUI

/// A non-blocking warning banner. Unlike a load error, which replaces the screen's
/// content, it leaves the surrounding content and controls in place; the core decides
/// when each notice clears. Used for:
///
/// - a failed download *operation* (a persistence write that didn't commit, or a file
///   that couldn't be removed), shown on the subscription detail list and on a single
///   episode's detail page; cleared by the next download action or a feed switch;
/// - the detail list's "couldn't update the episode list" notice, when a reload after a
///   refresh failed and the rows on screen may be out of date; cleared by a successful
///   reload or a feed switch.
struct NoticeBanner: View {
    @Environment(\.themeColors) private var themeColors
    let message: String
    /// A button beside the message that puts it right, when there is something to try again
    /// (a failed settings write); `nil` for a notice that only says what happened.
    var actionTitle: String?
    var action: (() -> Void)?

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            // Decorative: the message text conveys the warning, so keep VoiceOver from
            // announcing the icon's name ahead of it.
            Image(systemName: "exclamationmark.triangle.fill")
                .accessibilityHidden(true)
            Text(message)
                .font(.caption)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            if let actionTitle, let action {
                Button(actionTitle, action: action)
                    .font(.caption)
                    .buttonStyle(.borderless)
            }
        }
        .foregroundStyle(themeColors.error)
        .padding(.horizontal)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(themeColors.secondaryBackground)
    }
}

/// The notice while a settings write has failed (US-0236): the change works for now but may be gone
/// at the next launch, and "Try again" writes it again. It is on every screen that can make a
/// settings write: the library, the settings pages, a playlist's page (its editor saves from
/// there) and a show's page (its Sort menu writes the show's order). A write can fail after the
/// screen that made the change has closed, so it is shown where the listener is. Nothing is shown
/// otherwise.
struct SettingsSaveNotice: View {
    @ObservedObject var core: Core

    var body: some View {
        if let message = core.view.settingsSaveError {
            NoticeBanner(message: message, actionTitle: "Try again") {
                core.update(.retrySettingsSave)
            }
        }
    }
}
