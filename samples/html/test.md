# HTML

<!-- This comment is not shown in the Preview. -->

A closed section, click its title:

<details>
<summary>How to <b>build</b> it with <code>cargo</code></summary>

1. Install Rust
2. Run:

```sh
cargo run
```

<details>
<summary>A section inside</summary>

Nested text.

</details>

### Hidden heading

</details>

Open at first:

<details open>
<summary>Already open</summary>

Some *text*.

</details>

- In a list:
- <details><summary>Item section</summary>

  Its text.

  </details>
- Next item

Without a title, and all in one HTML block:

<details>
raw <u>html</u> text
</details>

A comment <!-- hidden too --> in a sentence. A line<br>break.

[A link to the hidden heading](#hidden-heading) opens its section.

## Keys, sub and sup

Press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>, or **bold <kbd>Esc</kbd>**.

H<sub>2</sub>O, E = mc<sup>2</sup>, x<sub>max</sub>, 10<sup>-3</sup>, the 2<sup>nd</sup>.

No such small letters, so only dimmed: a<sub>q</sub>, <sub>a longer note under a picture</sub>.

Not closed, shown as written: <kbd> and </sup>.

## Anchors

[To the target in a text](#in-text), [to the one in a closed section](#in-section),
[to H<sub>2</sub>O](#about-h2o).

<details>
<summary>Section with a target</summary>

Filler.

<a id="in-section"></a>

The target is just above this line.

</details>

### About H<sub>2</sub>O

A sentence with <a name="in-text"></a>a target in it.

Not rendered, shown as text:

<div align="center">Centered?</div>
