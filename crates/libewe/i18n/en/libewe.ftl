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

## Dates and times (calendar, date and time fields)
libewe-month-1 = January
libewe-month-2 = February
libewe-month-3 = March
libewe-month-4 = April
libewe-month-5 = May
libewe-month-6 = June
libewe-month-7 = July
libewe-month-8 = August
libewe-month-9 = September
libewe-month-10 = October
libewe-month-11 = November
libewe-month-12 = December
libewe-month-short-1 = Jan
libewe-month-short-2 = Feb
libewe-month-short-3 = Mar
libewe-month-short-4 = Apr
libewe-month-short-5 = May
libewe-month-short-6 = Jun
libewe-month-short-7 = Jul
libewe-month-short-8 = Aug
libewe-month-short-9 = Sep
libewe-month-short-10 = Oct
libewe-month-short-11 = Nov
libewe-month-short-12 = Dec
# Two-letter weekday names over a calendar, Monday first.
libewe-weekday-1 = Mo
libewe-weekday-2 = Tu
libewe-weekday-3 = We
libewe-weekday-4 = Th
libewe-weekday-5 = Fr
libewe-weekday-6 = Sa
libewe-weekday-7 = Su
libewe-previous-month = Previous month
libewe-next-month = Next month
libewe-am = AM
libewe-pm = PM
# Units in a duration helper: "11 h 30 min".
libewe-unit-hours = h
libewe-unit-minutes = min
libewe-ends-tomorrow = ends tomorrow
libewe-pick-a-date = Pick a date
libewe-date = Date
libewe-time = Time

## Key caps (as the Kbd component prints them)
libewe-key-super = Super
libewe-key-ctrl = Ctrl
libewe-key-alt = Alt
libewe-key-shift = Shift
libewe-key-space = Space
libewe-key-esc = Esc
libewe-key-enter = Enter
libewe-key-tab = Tab
libewe-key-backspace = Backspace
libewe-key-delete = Delete
libewe-key-insert = Insert
libewe-key-home = Home
libewe-key-end = End
libewe-key-page-up = Page Up
libewe-key-page-down = Page Down
libewe-key-print = Print

## App card (Komble)
libewe-app-install = Install
libewe-app-open = Open
libewe-app-update = Update
libewe-app-installing = Installing… { $percent }%
libewe-app-cancel-install = Cancel installing { $name }

## Media player
libewe-media-play = Play
libewe-media-pause = Pause
libewe-media-previous = Previous
libewe-media-next = Next
libewe-media-shuffle = Shuffle
libewe-media-repeat = Repeat
libewe-media-volume = Volume
libewe-media-position = Position
# The source line: the app and the place in its queue ("Music · 2 of 12").
libewe-media-queue = { $position } of { $total }
libewe-media-nothing = Nothing playing
libewe-media-nothing-hint = Media from any app appears here

## Install wizard
libewe-continue = Continue
libewe-wizard-step = Step { $current } of { $total }

## Settings page
libewe-advanced = Advanced
libewe-revert-title = Keep these settings?
libewe-revert-countdown = Reverting in { $seconds } s.
libewe-revert = Revert
libewe-revert-keep = Keep settings

## Appearance and accessibility
libewe-scheme-new = New scheme
libewe-scheme-options = Scheme options
libewe-scheme-duplicate = Duplicate
libewe-scheme-export = Export
libewe-scheme-builtin = Built in
libewe-wallpaper-add = Add picture
libewe-wallpaper-fit = Fit
libewe-wallpaper-fit-fill = Fill
libewe-wallpaper-fit-fit = Fit
libewe-wallpaper-fit-center = Center
libewe-wallpaper-fit-tile = Tile
libewe-wallpaper-follow = Follow the scheme
libewe-wallpaper-follow-description = Pick colors from this wallpaper
libewe-wallpaper-interval = Change every
libewe-interval-never = Never
libewe-interval-minutes = { $count ->
    [one] 1 minute
   *[other] { $count } minutes
}
libewe-interval-hours = { $count ->
    [one] 1 hour
   *[other] { $count } hours
}
libewe-look-corners = Corners
libewe-look-density = Density
libewe-look-density-description = How tall controls and rows are
libewe-look-outlines = Outlines
libewe-look-outlines-description = The line around controls, cards and panels
libewe-corner-none = Square
libewe-corner-small = Small
libewe-corner-medium = Medium
libewe-corner-large = Large
libewe-density-compact = Compact
libewe-density-comfortable = Comfortable
libewe-density-roomy = Roomy
libewe-stroke-none = None
libewe-stroke-thin = Thin
libewe-stroke-thick = Thick
libewe-apply = Apply
libewe-new = New
libewe-wifi = Wi-Fi
libewe-reduce-motion = Reduce motion
libewe-reduce-motion-description = Fades instead of slides; nothing moves more than it has to
libewe-reduce-transparency = Reduce transparency
libewe-reduce-transparency-description = Solid bar, dock and lock card; no blur
libewe-increase-contrast = Increase contrast
libewe-increase-contrast-description = Stronger outlines and text, thicker focus ring
libewe-text-size = Text size

## Wi-Fi picker
libewe-wifi-connected = Connected to { $network }
libewe-wifi-not-connected = Not connected. Pick a network.
libewe-wifi-off = Wi-Fi is off
libewe-wifi-turn-on = Turn on Wi-Fi
libewe-wifi-scanning = Looking for networks…
libewe-wifi-none = No networks found.
libewe-wifi-password = Password for { $network }
libewe-wifi-join = Join

## Bluetooth pairing
libewe-bt-pair = Pair
libewe-bt-allow = Allow
libewe-bt-deny = Deny
libewe-bt-confirm-title = Pair with { $device }?
libewe-bt-confirm-hint = Check that the same code shows on the device.
libewe-bt-pin-title = Enter the PIN for { $device }
libewe-bt-pin-label = PIN
libewe-bt-pin-hint = Often 0000 or 1234. Check the device’s manual.
libewe-bt-passkey-title = Enter the code shown on { $device }
libewe-bt-passkey-label = Code
libewe-bt-passkey-error = Use up to 6 digits
libewe-bt-display-title = Type this code on { $device }
libewe-bt-display-progress = { $typed } of { $total } typed. Type the code on the keyboard, then press Enter.
libewe-bt-authorize-title = Allow { $device } to connect?
libewe-bt-authorize-body = { $device } wants to use { $service }.

## Shell parts: the bar's status glyphs (what each says), tiles, notifications, OSD, widgets
libewe-status-network-busy = Connecting to the network
libewe-status-sync-busy = Syncing
libewe-status-sync-problem = Sync needs you
libewe-status-sync-offline = Sync is offline
libewe-status-notifications = { $count ->
    [one] 1 notification
   *[other] { $count } notifications
}
libewe-status-calendar = An event within the hour
libewe-status-wired = Wired network
libewe-status-wifi = Wi-Fi
libewe-status-wifi-on = Wi-Fi, { $network }
libewe-status-sound = Sound, { $level } percent
libewe-status-sound-muted = Sound, muted
libewe-status-mic = The microphone is in use
libewe-status-mic-app = { $app } is using the microphone
libewe-status-bluetooth = Bluetooth
libewe-status-bluetooth-on = Bluetooth, { $device }
libewe-status-power-saver = Power saver
libewe-status-power-balanced = Balanced power
libewe-status-power-performance = Performance power
libewe-status-battery = Battery, { $percent } percent
libewe-status-battery-charging = Battery, { $percent } percent, charging
libewe-workspace-chip = Workspace { $number }, open overview
libewe-dock-empty = empty
libewe-tile-details = { $feature } details
libewe-notification-reply = Reply
libewe-notification-send = Send
libewe-notification-more = { $count } more from { $app }
libewe-osd-muted = Muted
libewe-widget-pinned = Pinned
libewe-widget-lock = Lock
libewe-widget-hide = Hide
libewe-widget-move = Move
libewe-widget-unlock = Unlock
libewe-widget-pin = Pin above windows
libewe-widget-unpin = Unpin
libewe-widget-arrange-hint = Drag to move · Pinned stays above windows · Lock stops dragging ·
libewe-widget-done = Done

## Authentication prompt (the polkit agent)
libewe-auth-title = Authentication required
libewe-auth-reason = An app needs administrator rights to make this change.
libewe-auth-password-for = Password for { $user }
libewe-auth-password = Password
libewe-auth-checking = Checking…
libewe-auth-wrong = Wrong password. Try again.
libewe-auth-authenticate = Authenticate
