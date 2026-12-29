/* Times what a C program does with PUC-Rio Lua or LuaJIT. See host.h. */

#include "host.h"

#include "lauxlib.h"
#include "lua.h"
#include "lualib.h"

static lua_State *L;
static int script_add, loop_with, loop_without;

static lua_State *make(void) {
  lua_State *state = luaL_newstate();
  if (!state) fail("no memory for a state");
  luaL_openlibs(state);
  return state;
}

static void keep(void) { make(); }

static void make_and_free(void) { lua_close(make()); }

static int host_add(lua_State *state) {
  lua_pushinteger(state, luaL_checkinteger(state, 1) + luaL_checkinteger(state, 2));
  return 1;
}

/* Runs a script that returns a function, and gives the function's place in the registry. */
static int load(const char *script) {
  if (luaL_loadstring(L, script) || lua_pcall(L, 0, 1, 0)) fail(lua_tostring(L, -1));
  return luaL_ref(L, LUA_REGISTRYINDEX);
}

static void call(void) {
  lua_rawgeti(L, LUA_REGISTRYINDEX, script_add);
  lua_pushinteger(L, 20);
  lua_pushinteger(L, 22);
  if (lua_pcall(L, 2, 1, 0)) fail(lua_tostring(L, -1));
  if (lua_tointeger(L, -1) != 42) fail("a wrong sum");
  lua_pop(L, 1);
}

static void run(int loop) {
  lua_rawgeti(L, LUA_REGISTRYINDEX, loop);
  lua_pushcfunction(L, host_add);
  if (lua_pcall(L, 1, 1, 0)) fail(lua_tostring(L, -1));
  if (lua_tonumber(L, -1) != 4999950000.0) fail("a wrong sum");
  lua_pop(L, 1);
}

static void with(void) { run(loop_with); }

static void without(void) { run(loop_without); }

int main(void) {
  print_memory(1000, keep);
  print_state(1000, make_and_free);
  L = make();
  script_add = load("return function(a, b) return a + b end");
  print_call(call);
  loop_with = load("return function(add) local sum = 0 "
                   "for i = 0, " LOOPS " - 1 do sum = add(sum, i) end return sum end");
  loop_without = load("return function() local sum = 0 "
                      "for i = 0, " LOOPS " - 1 do sum = sum + i end return sum end");
  print_callback(with, without);
  lua_close(L);
  return 0;
}
