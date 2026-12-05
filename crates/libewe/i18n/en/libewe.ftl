# libewe's own words: what its widgets and dialogs say when an app does not
# say something itself. English is the source and the last fallback.
# Every id starts with `libewe-` so an app's catalogue never collides.
# Writing: US English, sentence case, verbs on buttons
# (design/system/guidelines/30-writing.md).

## Buttons and actions
libewe-back = Back
libewe-cancel = Cancel
libewe-close = Close
libewe-ok = OK
libewe-done = Done
libewe-open = Open
libewe-save = Save
libewe-delete = Delete
libewe-clear = Clear
libewe-retry = Try again
libewe-more = More
libewe-dismiss = Dismiss
libewe-remove = Remove
# The arrow of a split button: { $action } is its main action, lowercased.
libewe-more-options = More { $action } options

## Editing
libewe-copy = Copy
libewe-cut = Cut
libewe-paste = Paste
libewe-select-all = Select all
libewe-undo = Undo
libewe-redo = Redo

## Fields
libewe-search = Search
libewe-show-password = Show password
libewe-hide-password = Hide password
# Beside a field's label when it can be left empty.
libewe-optional = Optional
libewe-decrease = Decrease
libewe-increase = Increase
# A number stepper's buttons with what it counts: "Decrease gaps".
libewe-decrease-named = Decrease { $name }
libewe-increase-named = Increase { $name }
libewe-custom-color = Custom color
libewe-choose-file = Choose file

## Shortcut recorder
libewe-shortcut-press = Press the new shortcut…
libewe-shortcut-not-set = Not set
libewe-shortcut-clear = Clear shortcut
libewe-shortcut-reset = Reset to default
libewe-shortcut-conflict = Already used by “{ $action }”. Press another shortcut.

## File dialogs (titles for the shell's picker)
libewe-open-file = Open file
libewe-open-files = Open files
libewe-open-folder = Open folder
libewe-save-file = Save file

## About
# The title of an About dialog: "About ewe Files".
libewe-about = About { $app }
libewe-about-license = License
libewe-copy-debug-info = Copy debug info

## States
libewe-loading = Loading…
libewe-offline = Offline
libewe-offline-description = Check your connection, then try again.
libewe-items = { $count ->
    [one] One item
   *[other] { $count } items
}
