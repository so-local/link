# Line Width

Output on a terminal stops at a line width, 80 columns unless
`[output] width` says otherwise, and every line that continues wraps
under where it started.

## Where Lines Wrap

Output on a terminal is never wider than `width` columns, or the
terminal if it's narrower. With `width = "off"`, the terminal's own
width is the limit. Prose wraps there, and a line that continues wraps
under where it started: a field's value under its value, a Next's why
under its why, and a headline under its words, never under the mark or
the label. A table wider than the limit shows each row as fields. Code,
another program's lines and a tree's cells keep their lines whole. A
pipe or a file gets every line whole, whatever the setting.

## Turn the Limit Off

[`lnk output set width off`](../../../../../../../core/cli/docs/config/output.md#set-a-setting) makes the terminal's own width the limit, and
`LNK_OUTPUT_WIDTH=off` does the same for as long as it's set. A number of
columns, such as `100`, sets another limit, and one under 20 is refused.

```sh
lnk output set width off
```
