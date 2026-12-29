/* Times what a C program does with CPython. A state is a sub-interpreter, which has modules and
 * globals of its own. See host.h. */

#define PY_SSIZE_T_CLEAN
#include <Python.h>

#include "host.h"

static PyThreadState *main_state;
static PyObject *globals, *script_add, *loop_with, *loop_without, *host_function;

static PyThreadState *make(void) {
  PyThreadState *state = Py_NewInterpreter();
  if (!state) fail("no memory for a sub-interpreter");
  return state;
}

static void keep(void) {
  make();
  PyThreadState_Swap(main_state);
}

static void make_and_free(void) {
  Py_EndInterpreter(make());
  PyThreadState_Swap(main_state);
}

static PyObject *host_add(PyObject *self, PyObject *const *args, Py_ssize_t count) {
  (void)self;
  if (count != 2) return PyErr_Format(PyExc_TypeError, "add takes two numbers");
  long long a = PyLong_AsLongLong(args[0]), b = PyLong_AsLongLong(args[1]);
  if (PyErr_Occurred()) return NULL;
  return PyLong_FromLongLong(a + b);
}

static PyMethodDef HOST_ADD = {"add", (PyCFunction)(void (*)(void))host_add, METH_FASTCALL, NULL};

static PyObject *function(const char *name) {
  PyObject *found = PyDict_GetItemString(globals, name);
  if (!found) fail("the script lacks a function");
  return found;
}

static void call(void) {
  PyObject *args[2] = {PyLong_FromLongLong(20), PyLong_FromLongLong(22)};
  PyObject *sum = PyObject_Vectorcall(script_add, args, 2, NULL);
  if (!sum || PyLong_AsLongLong(sum) != 42) fail("a wrong sum");
  Py_DECREF(sum);
  Py_DECREF(args[0]);
  Py_DECREF(args[1]);
}

static void run(PyObject *loop) {
  PyObject *sum = PyObject_CallOneArg(loop, host_function);
  if (!sum || PyLong_AsLongLong(sum) != 4999950000) fail("a wrong sum");
  Py_DECREF(sum);
}

static void with(void) { run(loop_with); }

static void without(void) { run(loop_without); }

int main(void) {
  Py_Initialize();
  main_state = PyThreadState_Get();
  print_memory(20, keep);
  print_state(1, make_and_free);

  globals = PyModule_GetDict(PyImport_AddModule("__main__"));
  if (PyRun_SimpleString("def script_add(a, b): return a + b\n"
                         "def loop_with(add):\n"
                         "    sum = 0\n"
                         "    for i in range(" LOOPS "): sum = add(sum, i)\n"
                         "    return sum\n"
                         "def loop_without(add):\n"
                         "    sum = 0\n"
                         "    for i in range(" LOOPS "): sum = sum + i\n"
                         "    return sum\n"))
    fail("the script failed");
  script_add = function("script_add");
  loop_with = function("loop_with");
  loop_without = function("loop_without");
  host_function = PyCFunction_New(&HOST_ADD, NULL);
  print_call(call);
  print_callback(with, without);
  return 0;
}
