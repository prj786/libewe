# libewe — ქართული. A first draft by the toolkit's author: a native speaker
# should review it before it ships. Georgian is never uppercased, and a noun
# after a number stays singular ("3 ელემენტი").

## Buttons and actions
libewe-back = უკან
libewe-cancel = გაუქმება
libewe-close = დახურვა
libewe-ok = კარგი
libewe-done = მზადაა
libewe-open = გახსნა
libewe-save = შენახვა
libewe-delete = წაშლა
libewe-clear = გასუფთავება
libewe-retry = ხელახლა ცდა
libewe-more = მეტი
# TODO: native review
libewe-dismiss = დამალვა
# TODO: native review
libewe-remove = ამოშლა
# TODO: native review
libewe-more-options = { $action }: სხვა ვარიანტები

## Editing
libewe-copy = კოპირება
libewe-cut = ამოჭრა
libewe-paste = ჩასმა
libewe-select-all = ყველაფრის მონიშვნა
libewe-undo = დაბრუნება
libewe-redo = გამეორება

## Fields
libewe-search = ძიება
libewe-show-password = პაროლის ჩვენება
libewe-hide-password = პაროლის დამალვა
# TODO: native review
libewe-optional = არასავალდებულო
# TODO: native review
libewe-decrease = შემცირება
# TODO: native review
libewe-increase = გაზრდა
# TODO: native review
libewe-decrease-named = შემცირება: { $name }
# TODO: native review
libewe-increase-named = გაზრდა: { $name }
# TODO: native review
libewe-custom-color = საკუთარი ფერი
# TODO: native review
libewe-choose-file = ფაილის არჩევა

## Shortcut recorder
# TODO: native review
libewe-shortcut-press = დააჭირეთ ახალ კომბინაციას…
# TODO: native review
libewe-shortcut-not-set = არ არის მითითებული
# TODO: native review
libewe-shortcut-clear = კომბინაციის წაშლა
# TODO: native review
libewe-shortcut-reset = ნაგულისხმევის აღდგენა
# TODO: native review
libewe-shortcut-conflict = უკვე იყენებს „{ $action }“. დააჭირეთ სხვა კომბინაციას.

## File dialogs
libewe-open-file = ფაილის გახსნა
libewe-open-files = ფაილების გახსნა
libewe-open-folder = საქაღალდის გახსნა
libewe-save-file = ფაილის შენახვა

## About
# TODO: native review
libewe-about = { $app }-ის შესახებ
# TODO: native review
libewe-about-license = ლიცენზია
# TODO: native review
libewe-copy-debug-info = გამართვის ინფორმაციის კოპირება

## States
libewe-loading = იტვირთება…
# TODO: native review
libewe-offline = კავშირი არ არის
# TODO: native review
libewe-offline-description = შეამოწმეთ კავშირი და სცადეთ ხელახლა.
libewe-items = { $count ->
    [one] { $count } ელემენტი
   *[other] { $count } ელემენტი
}

## Dates and times
# TODO: native review
libewe-month-1 = იანვარი
# TODO: native review
libewe-month-2 = თებერვალი
# TODO: native review
libewe-month-3 = მარტი
# TODO: native review
libewe-month-4 = აპრილი
# TODO: native review
libewe-month-5 = მაისი
# TODO: native review
libewe-month-6 = ივნისი
# TODO: native review
libewe-month-7 = ივლისი
# TODO: native review
libewe-month-8 = აგვისტო
# TODO: native review
libewe-month-9 = სექტემბერი
# TODO: native review
libewe-month-10 = ოქტომბერი
# TODO: native review
libewe-month-11 = ნოემბერი
# TODO: native review
libewe-month-12 = დეკემბერი
# TODO: native review
libewe-month-short-1 = იან
# TODO: native review
libewe-month-short-2 = თებ
# TODO: native review
libewe-month-short-3 = მარ
# TODO: native review
libewe-month-short-4 = აპრ
# TODO: native review
libewe-month-short-5 = მაი
# TODO: native review
libewe-month-short-6 = ივნ
# TODO: native review
libewe-month-short-7 = ივლ
# TODO: native review
libewe-month-short-8 = აგვ
# TODO: native review
libewe-month-short-9 = სექ
# TODO: native review
libewe-month-short-10 = ოქტ
# TODO: native review
libewe-month-short-11 = ნოე
# TODO: native review
libewe-month-short-12 = დეკ
# TODO: native review
libewe-weekday-1 = ორ
# TODO: native review
libewe-weekday-2 = სა
# TODO: native review
libewe-weekday-3 = ოთ
# TODO: native review
libewe-weekday-4 = ხუ
# TODO: native review
libewe-weekday-5 = პა
# TODO: native review
libewe-weekday-6 = შა
# TODO: native review
libewe-weekday-7 = კვ
# TODO: native review
libewe-previous-month = წინა თვე
# TODO: native review
libewe-next-month = შემდეგი თვე
# TODO: native review
libewe-am = AM
# TODO: native review
libewe-pm = PM
# TODO: native review
libewe-unit-hours = სთ
# TODO: native review
libewe-unit-minutes = წთ
# TODO: native review
libewe-ends-tomorrow = მთავრდება ხვალ
# TODO: native review
libewe-pick-a-date = აირჩიეთ თარიღი
# TODO: native review
libewe-date = თარიღი
# TODO: native review
libewe-time = დრო

## Key caps (Georgian keyboards print them in Latin letters)
# TODO: native review
libewe-key-super = Super
# TODO: native review
libewe-key-ctrl = Ctrl
# TODO: native review
libewe-key-alt = Alt
# TODO: native review
libewe-key-shift = Shift
# TODO: native review
libewe-key-space = Space
# TODO: native review
libewe-key-esc = Esc
# TODO: native review
libewe-key-enter = Enter
# TODO: native review
libewe-key-tab = Tab
# TODO: native review
libewe-key-backspace = Backspace
# TODO: native review
libewe-key-delete = Delete
# TODO: native review
libewe-key-insert = Insert
# TODO: native review
libewe-key-home = Home
# TODO: native review
libewe-key-end = End
# TODO: native review
libewe-key-page-up = Page Up
# TODO: native review
libewe-key-page-down = Page Down
# TODO: native review
libewe-key-print = Print

## App card (Komble)
# TODO: native review
libewe-app-install = დაყენება
# TODO: native review
libewe-app-open = გახსნა
# TODO: native review
libewe-app-update = განახლება
# TODO: native review
libewe-app-installing = ყენდება… { $percent }%
# TODO: native review
libewe-app-cancel-install = { $name }: დაყენების გაუქმება

## Media player
# TODO: native review
libewe-media-play = დაკვრა
# TODO: native review
libewe-media-pause = პაუზა
# TODO: native review
libewe-media-previous = წინა
# TODO: native review
libewe-media-next = შემდეგი
# TODO: native review
libewe-media-shuffle = არეულად
# TODO: native review
libewe-media-repeat = გამეორება
# TODO: native review
libewe-media-volume = ხმა
# TODO: native review
libewe-media-position = პოზიცია
# TODO: native review
libewe-media-queue = { $position } / { $total }
# TODO: native review
libewe-media-nothing = არაფერი უკრავს
# TODO: native review
libewe-media-nothing-hint = აქ გამოჩნდება ნებისმიერი აპის მედია

## Install wizard
# TODO: native review
libewe-continue = გაგრძელება
# TODO: native review
libewe-wizard-step = ნაბიჯი { $current } / { $total }

## Settings page
# TODO: native review
libewe-advanced = დამატებითი
# TODO: native review
libewe-revert-title = დავტოვოთ ეს პარამეტრები?
# TODO: native review
libewe-revert-countdown = { $seconds } წამში დაბრუნდება წინა პარამეტრები.
# TODO: native review
libewe-revert = დაბრუნება
# TODO: native review
libewe-revert-keep = დატოვება

## Appearance and accessibility
# TODO: native review
libewe-scheme-new = ახალი სქემა
# TODO: native review
libewe-scheme-options = სქემის პარამეტრები
# TODO: native review
libewe-scheme-duplicate = დუბლირება
# TODO: native review
libewe-scheme-export = ექსპორტი
# TODO: native review
libewe-scheme-builtin = ჩაშენებული
# TODO: native review
libewe-wallpaper-add = სურათის დამატება
# TODO: native review
libewe-wallpaper-fit = მორგება
# TODO: native review
libewe-wallpaper-fit-fill = შევსება
# TODO: native review
libewe-wallpaper-fit-fit = ჩატევა
# TODO: native review
libewe-wallpaper-fit-center = ცენტრში
# TODO: native review
libewe-wallpaper-fit-tile = ფილებად
# TODO: native review
libewe-wallpaper-follow = სქემის მიყოლა
# TODO: native review
libewe-wallpaper-follow-description = ფერების აღება ამ ფონიდან
# TODO: native review
libewe-wallpaper-interval = შეცვლის სიხშირე
# TODO: native review
libewe-interval-never = არასდროს
# TODO: native review
libewe-interval-minutes = { $count ->
    [one] { $count } წუთი
   *[other] { $count } წუთი
}
# TODO: native review
libewe-interval-hours = { $count ->
    [one] { $count } საათი
   *[other] { $count } საათი
}
# TODO: native review
libewe-look-corners = კუთხეები
# TODO: native review
libewe-look-density = სიმჭიდროვე
# TODO: native review
libewe-look-density-description = რამდენად მაღალია ელემენტები და რიგები
# TODO: native review
libewe-look-outlines = კონტურები
# TODO: native review
libewe-look-outlines-description = ხაზი ელემენტების, ბარათებისა და პანელების გარშემო
# TODO: native review
libewe-corner-none = კვადრატული
# TODO: native review
libewe-corner-small = პატარა
# TODO: native review
libewe-corner-medium = საშუალო
# TODO: native review
libewe-corner-large = დიდი
# TODO: native review
libewe-density-compact = კომპაქტური
# TODO: native review
libewe-density-comfortable = კომფორტული
# TODO: native review
libewe-density-roomy = ფართო
# TODO: native review
libewe-stroke-none = არცერთი
# TODO: native review
libewe-stroke-thin = თხელი
# TODO: native review
libewe-stroke-thick = სქელი
# TODO: native review
libewe-apply = გამოყენება
# TODO: native review
libewe-new = ახალი
# TODO: native review
libewe-wifi = Wi-Fi
# TODO: native review
libewe-reduce-motion = მოძრაობის შემცირება
# TODO: native review
libewe-reduce-motion-description = გაცურების ნაცვლად გაქრობა; არაფერი მოძრაობს ზედმეტად
# TODO: native review
libewe-reduce-transparency = გამჭვირვალობის შემცირება
# TODO: native review
libewe-reduce-transparency-description = მყარი ზოლი, დოკი და დაბლოკვის ბარათი; დაბინდვის გარეშე
# TODO: native review
libewe-increase-contrast = კონტრასტის გაზრდა
# TODO: native review
libewe-increase-contrast-description = მკვეთრი კონტურები და ტექსტი, სქელი ფოკუსის ჩარჩო
# TODO: native review
libewe-text-size = ტექსტის ზომა

## Wi-Fi picker
# TODO: native review
libewe-wifi-connected = დაკავშირებულია: { $network }
# TODO: native review
libewe-wifi-not-connected = არ არის დაკავშირებული. აირჩიეთ ქსელი.
# TODO: native review
libewe-wifi-off = Wi-Fi გამორთულია
# TODO: native review
libewe-wifi-turn-on = Wi-Fi-ის ჩართვა
# TODO: native review
libewe-wifi-scanning = ქსელების ძიება…
# TODO: native review
libewe-wifi-none = ქსელები ვერ მოიძებნა.
# TODO: native review
libewe-wifi-password = { $network }: პაროლი
# TODO: native review
libewe-wifi-join = დაკავშირება

## Bluetooth pairing
# TODO: native review
libewe-bt-pair = დაწყვილება
# TODO: native review
libewe-bt-allow = დაშვება
# TODO: native review
libewe-bt-deny = უარყოფა
# TODO: native review
libewe-bt-confirm-title = დავაწყვილოთ { $device }?
# TODO: native review
libewe-bt-confirm-hint = შეამოწმეთ, რომ მოწყობილობაზე იგივე კოდი ჩანს.
# TODO: native review
libewe-bt-pin-title = შეიყვანეთ { $device }-ის PIN
# TODO: native review
libewe-bt-pin-label = PIN
# TODO: native review
libewe-bt-pin-hint = ხშირად 0000 ან 1234. იხილეთ მოწყობილობის სახელმძღვანელო.
# TODO: native review
libewe-bt-passkey-title = შეიყვანეთ { $device }-ზე ნაჩვენები კოდი
# TODO: native review
libewe-bt-passkey-label = კოდი
# TODO: native review
libewe-bt-passkey-error = გამოიყენეთ მაქსიმუმ 6 ციფრი
# TODO: native review
libewe-bt-display-title = აკრიფეთ ეს კოდი { $device }-ზე
# TODO: native review
libewe-bt-display-progress = აკრეფილია { $typed } / { $total }. აკრიფეთ კოდი კლავიატურაზე და დააჭირეთ Enter-ს.
# TODO: native review
libewe-bt-authorize-title = დავუშვათ { $device }-ის დაკავშირება?
# TODO: native review
libewe-bt-authorize-body = { $device } ითხოვს: { $service }.

## Shell parts
# TODO: native review
libewe-status-network-busy = ქსელთან დაკავშირება
# TODO: native review
libewe-status-sync-busy = სინქრონიზაცია
# TODO: native review
libewe-status-sync-problem = სინქრონიზაციას თქვენი ყურადღება სჭირდება
# TODO: native review
libewe-status-sync-offline = სინქრონიზაცია ხაზგარეშეა
# TODO: native review
libewe-status-notifications = { $count } შეტყობინება
# TODO: native review
libewe-status-calendar = მოვლენა ერთი საათის განმავლობაში
# TODO: native review
libewe-status-wired = სადენიანი ქსელი
# TODO: native review
libewe-status-wifi = Wi-Fi
# TODO: native review
libewe-status-wifi-on = Wi-Fi, { $network }
# TODO: native review
libewe-status-sound = ხმა, { $level } პროცენტი
# TODO: native review
libewe-status-sound-muted = ხმა გამორთულია
# TODO: native review
libewe-status-mic = მიკროფონი გამოიყენება
# TODO: native review
libewe-status-mic-app = { $app } იყენებს მიკროფონს
# TODO: native review
libewe-status-bluetooth = Bluetooth
# TODO: native review
libewe-status-bluetooth-on = Bluetooth, { $device }
# TODO: native review
libewe-status-power-saver = ენერგიის დაზოგვა
# TODO: native review
libewe-status-power-balanced = დაბალანსებული რეჟიმი
# TODO: native review
libewe-status-power-performance = მაქსიმალური წარმადობა
# TODO: native review
libewe-status-battery = ბატარეა, { $percent } პროცენტი
# TODO: native review
libewe-status-battery-charging = ბატარეა, { $percent } პროცენტი, იტენება
# TODO: native review
libewe-workspace-chip = სამუშაო სივრცე { $number }, მიმოხილვის გახსნა
libewe-dock-empty = ცარიელი
# TODO: native review
libewe-tile-details = { $feature }: დეტალები
# TODO: native review
libewe-notification-reply = პასუხი
# TODO: native review
libewe-notification-send = გაგზავნა
# TODO: native review
libewe-notification-more = კიდევ { $count } — { $app }
# TODO: native review
libewe-osd-muted = დადუმებულია
# TODO: native review
libewe-widget-pinned = მიმაგრებული
# TODO: native review
libewe-widget-lock = ჩაკეტვა
# TODO: native review
libewe-widget-hide = დამალვა
# TODO: native review
libewe-widget-move = გადატანა
# TODO: native review
libewe-widget-unlock = განბლოკვა
# TODO: native review
libewe-widget-pin = ფანჯრების ზემოთ მიმაგრება
# TODO: native review
libewe-widget-unpin = მოხსნა
# TODO: native review
libewe-widget-arrange-hint = გადაათრიეთ გადასატანად · მიმაგრებული რჩება ფანჯრების ზემოთ · ჩაკეტვა აჩერებს გადათრევას ·
# TODO: native review
libewe-widget-done = მზადაა

## Authentication prompt (the polkit agent)
# TODO: native review
libewe-auth-title = საჭიროა ავთენტიფიკაცია
# TODO: native review
libewe-auth-reason = ამ ცვლილებისთვის აპს ადმინისტრატორის უფლებები სჭირდება.
# TODO: native review
libewe-auth-password-for = { $user }-ის პაროლი
libewe-auth-password = პაროლი
libewe-auth-checking = მოწმდება…
libewe-auth-wrong = პაროლი არასწორია. სცადეთ ხელახლა.
# TODO: native review
libewe-auth-authenticate = დადასტურება
