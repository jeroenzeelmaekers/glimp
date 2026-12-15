# Security Policy

Glimp is an early, personal project without a guaranteed security maintenance window.

## Reporting a vulnerability

Please do not open a public issue for a suspected vulnerability. Use GitHub's private reporting
(**Security › Report a vulnerability** on this repository) and include the affected version or
commit, your macOS version, the impact and the smallest reproduction you have. Leave out
screenshots that show anything private.

## Scope

Glimp holds the Screen Recording permission, and Accessibility when Auto-Scroll is used. It makes
no network requests and sends no telemetry: captures go only to the save folder, the clipboard, a
drag destination or `~/Library/Caches/Glimp`. Preferences live in
`~/Library/Application Support/Glimp/prefs.conf`.
