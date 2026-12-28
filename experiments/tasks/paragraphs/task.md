The function `paragraphs(text, width)` puts the words of a text into lines, and returns them as one string:

- One or more empty lines stand between two paragraphs of `text`. It can also start and end with empty lines.
- Each line of the result holds as many words as fit into `width` characters, with one space between two words. A word that is longer than `width` stands alone in its line.
- When a paragraph starts with `- `, it is an item of a list. Its lines after the first then start with two spaces, which count as part of `width`.
- In the result, one empty line stands between two paragraphs, and none at the start or the end.

The program below gets some texts wrong. Correct it.
