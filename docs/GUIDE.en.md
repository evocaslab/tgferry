# Move messages between two Telegram chats

Note: if the banner at the top says "demo", the app runs on a pretend account and nothing real is touched.

## Why there are two logins {#why-two}

You enter two different things, once each:

1. **Two keys for the app** (`api_id` and `api_hash`). Telegram gives every third-party app its own keys. You create
   them yourself, once, on Telegram's website. They are stored only on this computer and are never shared.
2. **Your account login**: phone number, a code from Telegram, and the two-step password if you have one. This is the
   same login as in any Telegram app.

## Step 1. Get the two keys (once) {#keys}

1. Open <https://my.telegram.org> and log in with your phone number, like +380501234567. Telegram sends the code to
   your Telegram app (not an SMS).
2. Click "API development tools" (<https://my.telegram.org/apps>).
3. Fill the form. Only the first two fields matter, you can copy these:
   - App title: `Media Move`
   - Short name: `mediamove`
   - URL: leave empty
   - Platform: `Desktop`
   - Description: `Moves my own messages between my chats`
4. Press "Create application". The next page shows `App api_id` (a number, like `1234567`) and `App api_hash` (32
   letters and digits, like `0123456789abcdef0123456789abcdef`).
5. In this app open the Login screen, paste both values into "Telegram API keys" and press "Save keys".

Keep the two values private: they identify your app. If the page shows only "ERROR", wait a few minutes and try
again, and switch off any VPN.

## Step 2. Log in to your account {#login}

1. On the Login screen, type your phone number with the country code, like +380501234567, and press "Send code".
2. Telegram sends a code to your Telegram app (a chat called "Telegram"). Type it and press "Confirm code".
3. If your account has a two-step password, type it too and press "Confirm password". If not, nothing more to do.

"Stay logged in on this computer" keeps you logged in at the next start. "Log out" removes the saved login.

## Step 3. Move the messages {#move}

1. Open the Transfer screen. Step 1: pick the chat to move FROM. Your recent chats show at once; to find another one,
   type a part of its title, an @username, a t.me link or an id, and wait a moment. Step 2: pick the chat to move TO
   (a chat of the same account, for example Saved Messages) the same way. "Change" picks another chat. Chats pinned in Telegram come first, marked "pinned in Telegram". The star at the end of a row is tgferry's own: a starred chat comes next in both lists, even an old one, so both kinds are one click away. The chats of the last transfer are picked
   again by themselves while they are among your recent chats.
2. Step 3: tick what to move: text, photos, videos, files and so on. Every type is ticked at first: untick what you do not need, or press "Clear all" (or "Select all"). The choice is
   remembered for next time.
3. Look at the preview: how many messages will move. Nothing moves yet.
4. A very big chat (tens of thousands of messages): fill in "Page size" and/or "Search text" under "Big chat". The app
   then reads the chat one page at a time instead of all at once, moves only the messages whose text or caption
   contains the search text, and remembers where it stopped, so a stopped run goes on from there. "Start from the
   oldest message" ignores that memory (what is already moved is still skipped). The message and size limits do not
   work together with these two fields. The app shows the saved position.
   "Page size" (500 if empty) is the size of one part; the status shows the part. A message that cannot be copied is
   listed as failed and tried again next time; a part that cannot be read stops the run, which goes on from there.
5. Press Start. Messages move in their original order. Pause and Resume work at any time; the same message is never
   moved twice. While it runs you see the count done, each type's count, the speed over the last minute and the time
   left (a page-by-page run shows no time left: it does not know the total yet).
6. "Delete the moved messages from the source chat" is off by default. If you turn it on, the app asks you to confirm
   the count first. Deleting cannot be undone.

## Something went wrong {#problems}

- "Wrong code": the code is old or mistyped. Ask for a new one.
- "Wrong password": check the two-step password and try again.
- "Waiting for Telegram": Telegram asked the app to slow down. It shows how long is left and continues by itself
  while open. You can pause or cancel, or untick "Continue by itself". "Your account is at risk" (3 waits in an hour,
  or one over 15 minutes): the transfer goes on, but it is safer to pause it and try again some hours later.
- A chat does not allow forwarding: the app copies the messages instead, which is slower.
- The app closed in the middle (or crashed), or you paused: open it again and press Resume (it never starts by itself; copied items are not sent twice). A saved request that cannot be read is kept aside and you start again.
- An album arrived only in part: the report lists it as failed with the reason "partial". The app does not send it again
  and never deletes it from the source. Look at the destination and forward what is missing yourself.
- No chats show in the picker: log in first. A chat you cannot find: type at least 2 letters of its title, or its
  @username or t.me link.

## Your data {#data}

- Everything stays on your computer. The app talks only to Telegram.
- Secret chats cannot be copied (Telegram keeps them on one device).
- To remove access completely: press Log out, then in Telegram open Settings, Devices and end the app's session.
- Do not use the app on a computer you do not trust.
