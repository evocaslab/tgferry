# Security

## Supported versions

Only the latest release gets fixes. A fix ships as the next patch release; tags are never moved.

## Reporting a vulnerability

Report it privately through GitHub's "Report a vulnerability" button on the repository's Security tab (a private
security advisory), not in a public issue. Say which version or commit you used and how to reproduce it. Never send
your `api_id`, `api_hash`, session file or login codes. Expect a first answer within a week.

## What the app keeps

The `api_id` and `api_hash`, the session file and the transfer state stay in the OS app folders on your computer
(`tgferry-cli paths` prints them), private to your user. They are never logged and never sent anywhere but Telegram.
