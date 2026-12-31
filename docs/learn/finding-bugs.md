# Finding bugs, and keeping them out

Lessons from bugs that took longer than they should have.

## Test what the user sees

"I can't select this text", said the report. The test dragged the mouse,
copied, and got the right text: no bug, it seemed. The text *was* selected;
only its highlight was not drawn. State can be right while the picture is
wrong. When the complaint is about something visible, check the painted
result (rectangles, colors, a screenshot), not only the state behind it.

## Reproduce with the same file and the same steps

A smaller example made from memory leaves out what matters: a line between
two images, a selection that reaches the *end* of the line, a key pressed
just before. Take the user's file (a copy), do what they did, in order, and
only then make it smaller, checking at each cut that the bug is still there.

If it does not reproduce, that is information about the example, not proof
that there is no bug. Ask what differs.

## Partial symptoms point at boundaries

"The highlight vanishes just before I reach the end" is worth more than "it
does not work". It said that all was fine up to the last character, so the
cause was in what happens at the end of the line, a few lines of code to
read.

## A new test must fail without the fix

Run it once with the fix taken out. A test that passes both ways checks
something else. This also shows that the fix is what changed the result.

## Read the source of the library

When your own code looks right, follow the call into the dependency; with
Cargo it is all in `~/.cargo/registry/src`. Two of these bugs were a dozen
lines inside GPUI. Then write down the bug and the workaround next to
each other, or someone will remove the odd-looking code later.

## Compare a rewrite with the old code

For a faster version of something that worked, the old code is the best
test there is: run both on real files and on many random inputs, and compare.
Random texts made of the characters the code cares about find more than
random letters.
