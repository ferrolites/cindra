# Sorting in Rust

Use `sort` when the order of **equal items** matters, and `sort_unstable` when it
*does not*. The second is usually faster and ~~never~~ does not allocate.

## An example

```rust
fn main() {
    let mut names = vec!["Grace", "Ada", "Linus"];
    names.sort();
    println!("{names:?}");
}
```

This prints `["Ada", "Grace", "Linus"]`.

### What to choose

1. Do you need equal items to keep their order?
   - Yes: `sort`
   - No: `sort_unstable`
     - It is still correct, only the order of equals can change.
2. Do you sort by a value that is slow to compute?

   Then use `sort_by_cached_key`, which computes it once for each item.

> **Note:** floats have no total order, because of `NaN`.
>
> Use `f64::total_cmp`.

| Method | Stable | Allocates |
| --- | --- | --- |
| `sort` | yes | yes |
| `sort_unstable` | no | no |

- [x] Read this
- [ ] Try it

---

More is in [the documentation](https://doc.rust-lang.org/std/primitive.slice.html).
