This program turns comma-separated text into a table. `{{table}}("name,cups\nann,2\nbartholomew,10")` returns these lines as one string:

```text
name        | cups
------------+-----
ann         | 2
bartholomew | 10
```

Change it in three ways:

1. A field of the text can stand in double quotes. It can then hold commas, and each pair of double quotes in it stands for one double quote. No field holds a line break. So the line `"Smith, ""Al""",3` holds the fields `Smith, "Al"` and `3`.
2. A column in which every field below the header is a number is aligned to the right, its header included. A number is one or more digits, which can have a `-` before them, and can have a `.` and one or more digits after them. Without a row below the header, no column is.
3. `{{table}}` takes a second argument, `total`, which can be left out. It names a column of numbers. The table then ends with another line of dashes, and a row that holds `total` in the first column, the sum of the named column in that column, written with two decimals, and nothing in the others. The new row counts for the width of the columns. The first column is never the one that `total` names.

As before, no line of the table ends with a space.
