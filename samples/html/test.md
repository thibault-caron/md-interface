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

Not rendered, shown as text:

<div align="center">Centered?</div>
