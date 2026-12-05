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
