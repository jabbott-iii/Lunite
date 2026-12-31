# Run Lunite from Rust

The `lunite` crate holds the whole language, with no other company's code. It
isn't on crates.io yet: version 0.1.0 there only reserves the name, so take it
from the repository.

```bash
cargo add lunite --git https://github.com/jabbott-iii/Lunite
```

## Example

```rust
use lunite::{Api, Error, Limits, Lua, Options, Table, UserData, UserDataMethods};

struct Door {
    open: bool,
}

impl UserData for Door {
    const NAME: &'static str = "Door";

    fn add_methods(methods: &mut UserDataMethods<Self>) {
        methods.add_getter("open", |_, door| Ok(door.open));
        methods.add_method_mut("toggle", |_, door, ()| {
            door.open = !door.open;
            Ok(())
        });
    }
}

fn main() -> Result<(), Error> {
    // The safe libraries, no files, 16 MB of memory, and 10 million instructions a call.
    let limits = Limits::default().memory(16 << 20).instructions(10_000_000);
    let mut lua = Lua::new(Options::default().limits(limits))?;
    lua.set_output_sink(|bytes: &[u8]| print!("{}", String::from_utf8_lossy(bytes)));

    // What the script can call.
    let api = Api::new()
        .function("door", |_, ()| Ok(Door { open: false }))
        .function("damage", |_, (base, armor): (i64, Option<i64>)| {
            let armor = armor.unwrap_or(0);
            if armor < 0 {
                return Err(Error::runtime("armor can't be negative"));
            }
            Ok((base - armor).max(0))
        })
        .constant("LEVEL", 3_i64);
    lua.install(&api)?;

    // Values in and out.
    let config: Table = lua
        .load("return {name = 'keep', rooms = [4, 2]}")
        .name("=config")
        .eval()?;
    let rooms: Vec<i64> = config.raw_get(&mut lua, "rooms")?;
    assert_eq!(rooms, [4, 2]);
    lua.globals()?.raw_set(&mut lua, "config", config)?;

    // Run a script for what it does, or for what it returns.
    lua.load("print('ready')").exec()?;
    let result: (String, bool, i64) = lua
        .load("local d = door() d:toggle() return config.name, d.open, damage(9, LEVEL)")
        .eval()?;
    assert_eq!(result, ("keep".to_owned(), true, 6));

    // An error carries its message, its place, and often a hint.
    let Err(Error::Runtime(error)) = lua.load("return damage(1, -1)").eval::<i64>() else {
        panic!("the script raises an error");
    };
    assert_eq!(error.message, b"armor can't be negative");

    // A limit stops a script that never ends, and the state is ready for the next call.
    let stopped = lua.load("while true do end").exec();
    assert!(matches!(stopped, Err(Error::Limit(_))));

    // A function to call many times.
    let double = lua.load("local n = ... return n * 2").into_function()?;
    let doubled: i64 = double.call(&mut lua, 21)?;
    assert_eq!(doubled, 42);
    Ok(())
}
```

## What to know

- **Output is dropped** until you call `set_output_sink`.
- `Options::default()` has the safe libraries, no files, and finite limits.
  `Options::trusted()` has every library, every file, the shell, and no limits:
  use it only for scripts you wrote.
- Lunite isn't ready for code from people you don't trust. Limits stop an
  endless loop and a growing table, but known gaps remain.
- Every operation takes its state first: `&mut lua` in the host, and the first
  argument, `cx`, in a Rust function that a script calls.
- A state and its values stay on the thread that made them. That thread needs a
  stack of 1 MB in a release build and 4 MB in a debug build, or a script's
  nested calls can overflow it, which ends the process. Rust gives a new thread
  2 MB, so in a debug build, ask for more with
  `std::thread::Builder::stack_size`.
- `i64` takes an integer, never a float. `f64` takes both. Strings and numbers
  never convert to each other. `Option<T>` takes `nil` as `None`. `Vec<T>` is a
  list, `HashMap<K, V>` a table, `HashSet<T>` a set, and `Vec<u8>` a string's
  bytes. A tuple holds several arguments or results.
- Return `Err(Error::runtime("why"))` from a Rust function to raise an error in
  the script.
- `Lua::add_module` and `Lua::add_source_module` give scripts modules for
  `require`, without files.
- `Lua::spawn` makes a task that a script can pause to wait for the host.

For everything else, run `cargo doc --open -p lunite`, which describes every
type with an example.
