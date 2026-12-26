# User stories: tgferry

Reviewed against the code on 2026-11-29.

One entry per goal a person or agent reaches with tgferry, the Given/When/Then lines that confirm it, and the
test that proves it. Status: `built` (every line names a test that exists), `partial`, `planned`, `gap`. The structure
is in [ARCHITECTURE.md](../ARCHITECTURE.md), the person's guide in [GUIDE.en.md](GUIDE.en.md). Rust tests sit in the
`#[cfg(test)]` module of the file the story names.

## Index

| Id | Goal | Actor | Status |
| --- | --- | --- | --- |
| US-1 | try every step on a fake account | person deciding whether to use the tool | built |
| US-2 | log in myself and keep my secrets on my computer | account owner | built |
| US-3 | find the source and destination chats without listing every dialog | account owner | built |
| US-4 | move only the content types and period I choose | account owner | built |
| US-5 | see the plan before anything moves | account owner or AI agent | built |
| US-6 | stop and resume without losing or duplicating messages | account owner | built |
| US-7 | copy out of a protected chat | account owner | built |
| US-8 | keep a report and optionally clear the moved messages from the source | account owner | built |
| US-9 | follow each step and error in my language | person who is not an engineer | built |

## US-1: try every step on a fake account

```yaml
schema: 1
id: US-1
actor: person deciding whether to use the tool
goal: try every step on a fake account
why: so that I see what the tool does before I give it my Telegram login
status: built
accept:
  - gwt: Given the demo account (tgferry-cli --demo, core/src/fake.rs), when I list its chats, then the counts per type and the total print without any network.
    test: list_demo_prints_counts_per_type_and_the_total
  - gwt: Given tgferry-cli login --demo, when I type code 11111, or 22222 and the password demo, then it says logged in.
    test: demo_login_walks_phone_code_and_password
proof:
  cmd: just rust-cli list --demo
```

## US-2: log in myself and keep my secrets on my computer

```yaml
schema: 1
id: US-2
actor: account owner
goal: log in myself and keep my secrets on my computer
why: so that nobody else handles my api keys, code or two-step password
status: built
accept:
  - gwt: Given no saved keys, when I type api_id and api_hash once, then they are saved owner-only, never printed, and not asked again.
    test: the_api_keys_are_asked_once_saved_private_and_never_printed
  - gwt: Given a saved session, when I run tgferry-cli logout, then the session file and its side files are deleted.
    test: logout_deletes_the_session_file_and_its_side_files
  - gwt: Given a wrong code or password, when I submit it, then the command stops with Telegram's reason.
    test: a_wrong_code_or_password_stops_with_telegrams_reason
```

## US-3: find the source and destination chats without listing every dialog

```yaml
schema: 1
id: US-3
actor: account owner
goal: find the source and destination chats without listing every dialog
why: so that a big account is not read whole just to pick two chats
status: built
accept:
  - gwt: Given a title, @username, t.me link or id, when I search, then the reference is understood (core/src/chat_ref.rs).
    test: ids_usernames_and_links_are_understood
  - gwt: Given a query already searched, when I search it again soon, then the cached answer is reused (core/src/search.rs).
    test: a_query_is_searched_once_then_reused_until_it_gets_old
  - gwt: Given the chat picker, when it opens, then the caret is in the search and the arrows walk the results.
    test: autofocus puts the caret in the search; arrows walk the results and back
```

## US-4: move only the content types and period I choose

```yaml
schema: 1
id: US-4
actor: account owner
goal: move only the content types and period I choose
why: so that the destination gets just what I want
status: built
accept:
  - gwt: Given --kind photo --kind video, when I copy, then only those types move.
    test: only_the_chosen_kinds_move_and_a_restricted_chat_is_copied
  - gwt: Given --since, --until or --max-messages, when I plan, then the plan is cut and a backwards range is refused.
    test: a_date_range_and_the_limits_cut_the_plan_and_a_backwards_range_is_refused
  - gwt: Given the Transfer screen, when I fill the date fields, then the preview is asked again with the period.
    test: the date fields are labelled, ask the preview again, reach Start, and an empty period says so
```

## US-5: see the plan before anything moves

```yaml
schema: 1
id: US-5
actor: account owner or AI agent
goal: see the plan before anything moves
why: so that I can check the numbers before anything is written to the destination
status: built
accept:
  - gwt: Given copy --dry-run, when it runs, then it prints the plan line and writes no state.
    test: copy_dry_run_writes_no_state_and_copy_then_rerun_is_idempotent
  - gwt: Given copy --dry-run --list, when it runs, then one line per unit follows the plan line.
    test: list_prints_one_line_per_unit_after_the_plan_line
proof:
  cmd: just rust-cli copy --demo --from 1 --to 5 --kind photo --dry-run
```

## US-6: stop and resume without losing or duplicating messages

```yaml
schema: 1
id: US-6
actor: account owner
goal: stop and resume without losing or duplicating messages
why: so that an interruption or a Telegram rate limit costs nothing
status: built
accept:
  - gwt: Given a run that was stopped, when I resume it, then every item moves exactly once (core/src/transfer.rs).
    test: stop_then_resume_moves_every_item_exactly_once
  - gwt: Given a FLOOD_WAIT too long to sleep, when it comes, then the run pauses with its state saved.
    test: a_flood_wait_too_long_pauses_with_the_state_saved
  - gwt: Given a file already at the destination under the same unique id, when I plan, then it is skipped (core/src/present.rs).
    test: the_same_unique_id_is_present_whatever_the_name
  - gwt: Given a send that arrived but whose answer was lost, when the run tries again, then it is not sent twice (core/src/transfer.rs).
    test: a_send_whose_answer_was_lost_is_not_sent_again_by_the_retry
  - gwt: Given an album that arrived only in part, when the run ends, then it is failed, not deletable and not sent again.
    test: an_album_forwarded_in_part_is_failed_never_moved_never_deletable_and_not_sent_again
```

## US-7: copy out of a protected chat

```yaml
schema: 1
id: US-7
actor: account owner
goal: copy out of a protected chat
why: so that a chat with "restrict saving content" is not a dead end
status: built
accept:
  - gwt: Given a protected source, when I copy, then the plan says by copy and each message is re-uploaded.
    test: only_the_chosen_kinds_move_and_a_restricted_chat_is_copied
  - gwt: Given a secret chat, the same chat twice or an unknown id, when I copy, then the command is refused.
    test: bad_chats_and_kinds_are_refused
```

## US-8: keep a report and optionally clear the moved messages from the source

```yaml
schema: 1
id: US-8
actor: account owner
goal: keep a report and optionally clear the moved messages from the source
why: so that I can prove the move and free the source chat
status: built
accept:
  - gwt: Given --report FILE.json, when the run ends, then the report is written; another extension is refused before the run.
    test: a_bad_report_extension_is_refused_before_the_run_and_a_good_one_is_written
  - gwt: Given the window, when I ask to delete, then it needs a finished transfer and the confirmed count (tgferry-app/src/commands.rs).
    test: deleting_needs_a_finished_transfer_and_the_confirmed_count
  - gwt: Given a finished transfer, when the deletion is planned, then only moved, not failed, messages of the ticked types qualify (core/src/cleanup.rs).
    test: only_moved_and_not_failed_messages_of_the_ticked_types_qualify
```

## US-9: follow each step and error in my language

```yaml
schema: 1
id: US-9
actor: person who is not an engineer
goal: follow each step and error in my language
why: so that I know whether to wait, retry or stop
status: built
accept:
  - gwt: Given the texts in assets/i18n, when the app starts, then Ukrainian and English have exactly the same keys.
    test: both_languages_have_exactly_the_same_keys
  - gwt: Given a command that fails, when its activity event is recorded, then it carries the code, its text and the detail (tgferry-app/src/activity.rs).
    test: a_failure_carries_the_code_its_text_and_the_detail
  - gwt: Given several operations, when the status bar asks, then the newest open one is the current action.
    test: the_current_action_is_the_newest_open_operation
```
