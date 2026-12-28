Write a function `free_slots(busy, start, stop, length)` that finds when a meeting fits into a day.

`busy` is a list of the times when someone is busy, each a list `[from, to]`. They are in no order, may overlap, and may lie partly or wholly before `start` or after `stop`, which bound the day. Every time is a string such as `"09:30"`. `length` is a number of minutes, at least 1.

Return every stretch of the day that no busy time covers and that is at least `length` minutes long, as a list of lists `[from, to]` in order. Don't change `busy`.

For example, `free_slots([["13:00", "14:30"], ["09:00", "10:15"]], "09:00", "17:00", 60)` returns `[["10:15", "13:00"], ["14:30", "17:00"]]`.
