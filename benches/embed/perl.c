/* Times what a C program does with Perl. See host.h. */

#include <EXTERN.h>
#include <perl.h>
#include <XSUB.h>

#include "host.h"

static PerlInterpreter *my_perl;
static SV *script_add, *loop_with, *loop_without;

static PerlInterpreter *make(void) {
  static char *arguments[] = {"", "-e", "0", NULL};
  PerlInterpreter *made = perl_alloc();
  if (!made) fail("no memory for an interpreter");
  my_perl = made;
  PERL_SET_CONTEXT(made);
  perl_construct(made);
  PL_exit_flags |= PERL_EXIT_DESTRUCT_END;
  if (perl_parse(made, NULL, 3, arguments, NULL) || perl_run(made)) fail("the script failed");
  return made;
}

static void keep(void) { make(); }

static void make_and_free(void) {
  PerlInterpreter *made = make();
  PL_perl_destruct_level = 1;
  perl_destruct(made);
  perl_free(made);
}

XS(host_add) {
  dXSARGS;
  if (items != 2) croak("add takes two numbers");
  ST(0) = sv_2mortal(newSViv(SvIV(ST(0)) + SvIV(ST(1))));
  XSRETURN(1);
}

static void call(void) {
  dSP;
  ENTER;
  SAVETMPS;
  PUSHMARK(SP);
  mXPUSHi(20);
  mXPUSHi(22);
  PUTBACK;
  call_sv(script_add, G_SCALAR);
  SPAGAIN;
  if (POPi != 42) fail("a wrong sum");
  PUTBACK;
  FREETMPS;
  LEAVE;
}

static void run(SV *loop) {
  dSP;
  ENTER;
  SAVETMPS;
  PUSHMARK(SP);
  call_sv(loop, G_SCALAR | G_NOARGS);
  SPAGAIN;
  if (POPi != 4999950000) fail("a wrong sum");
  PUTBACK;
  FREETMPS;
  LEAVE;
}

static void with(void) { run(loop_with); }

static void without(void) { run(loop_without); }

static SV *function(const char *name) {
  CV *found = get_cv(name, 0);
  if (!found) fail("the script lacks a function");
  return (SV *)found;
}

int main(int count, char **arguments, char **environment) {
  PERL_SYS_INIT3(&count, &arguments, &environment);
  print_memory(100, keep);
  print_state(20, make_and_free);

  make();
  newXS("host_add", host_add, __FILE__);
  eval_pv("sub script_add { return $_[0] + $_[1] }"
          "sub loop_with { my $sum = 0; $sum = host_add($sum, $_) for 0 .. " LOOPS " - 1; return $sum }"
          "sub loop_without { my $sum = 0; $sum = $sum + $_ for 0 .. " LOOPS " - 1; return $sum }",
          TRUE);
  script_add = function("script_add");
  loop_with = function("loop_with");
  loop_without = function("loop_without");
  print_call(call);
  print_callback(with, without);
  perl_destruct(my_perl);
  perl_free(my_perl);
  PERL_SYS_TERM();
  return 0;
}
