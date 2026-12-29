//! Runs a web app. Its script returns two functions: `get` gives the page, and `post` takes a form.

use lunite::{Error, Function, Limits, Lua, Options, Table};

use crate::http::{self, Request};

/// An app that is running. What its script keeps in memory lasts from one request to the next.
pub(crate) struct App {
    lua: Lua,
    get: Function,
    post: Option<Function>,
}

impl App {
    /// Runs the script of the file `name` in a state with `options`.
    pub(crate) fn new(name: &str, script: &str, options: Options) -> Result<Self, Error> {
        // The script has no files, no shell, and 16 MB of memory. A request may run 10,000,000
        // instructions.
        let limits = Limits::default().memory(16 << 20).instructions(10_000_000);
        let mut lua = Lua::new(options.limits(limits))?;

        // A Rust function that the script can call.
        let escape = lua.create_function(|_, text: String| Ok(http::escape(&text)))?;
        lua.globals()?.raw_set(&mut lua, "escape", escape)?;

        let app: Table = lua.load(script).name(format!("@{name}")).eval()?;
        Ok(Self {
            get: app.raw_get(&mut lua, "get")?,
            post: app.raw_get(&mut lua, "post")?,
            lua,
        })
    }

    /// Answers a request. When the script fails or never ends, its error is the answer, and the
    /// server goes on.
    pub(crate) fn answer(&mut self, request: Request) -> String {
        self.run(request)
            .unwrap_or_else(|error| http::failure(&error.to_string()))
    }

    fn run(&mut self, request: Request) -> Result<String, Error> {
        match (request, &self.post) {
            (Request::Get(query), _) => {
                let page: String = self.get.call(&mut self.lua, query)?;
                Ok(http::page(&page))
            }
            (Request::Post(form), Some(post)) => {
                let () = post.call(&mut self.lua, form)?;
                Ok(http::back_to_the_page())
            }
            (Request::Style, _) => Ok(http::style()),
            (Request::Post(_) | Request::Other, _) => Ok(http::not_found()),
        }
    }
}
