/* What the programs in this folder share. Each embeds one language in a C program, and does what
 * crates/lunite/benches/embed.rs does with Lunite, in the same way: it prints a line for each
 * figure, with its name and its value. benches/compare.py builds and runs them. */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

/* How many times each operation is timed. The median leaves out what other programs disturbed. */
#define ROUNDS 31

/* How many times a script's loop calls the host's function. */
#define LOOPS "100000"

static void fail(const char *what) {
  fprintf(stderr, "%s\n", what);
  exit(1);
}

static int ascending(const void *a, const void *b) {
  double x = *(const double *)a, y = *(const double *)b;
  return (x > y) - (x < y);
}

/* The median time in nanoseconds that one of `count` runs of `operation` takes. */
static double median(int count, void (*operation)(void)) {
  double rounds[ROUNDS];
  for (int i = 0; i < ROUNDS; i++) {
    struct timespec start, end;
    clock_gettime(CLOCK_MONOTONIC, &start);
    for (int j = 0; j < count; j++) operation();
    clock_gettime(CLOCK_MONOTONIC, &end);
    rounds[i] = ((end.tv_sec - start.tv_sec) * 1e9 + (end.tv_nsec - start.tv_nsec)) / count;
  }
  qsort(rounds, ROUNDS, sizeof *rounds, ascending);
  return rounds[ROUNDS / 2];
}

/* The bytes of this process that are in memory, as Linux counts them. */
static double resident(void) {
  FILE *status = fopen("/proc/self/status", "r");
  char line[256];
  double kib = -1;
  while (status && fgets(line, sizeof line, status)) sscanf(line, "VmRSS: %lf kB", &kib);
  if (!status || kib < 0) fail("Linux doesn't say how much memory this process takes");
  fclose(status);
  return kib * 1024;
}

/* Prints the bytes that this process's memory grows by for each of `count` states that `make`
 * makes. It comes first, while the process has freed no memory that a state could take again. */
static void print_memory(int count, void (*make)(void)) {
  double before = resident();
  for (int i = 0; i < count; i++) make();
  printf("memory %.2f\n", (resident() - before) / count / 1e3);
}

/* Prints the time in microseconds that it takes to make a state and free it. */
static void print_state(int count, void (*make_and_free)(void)) {
  printf("state %.2f\n", median(count, make_and_free) / 1e3);
}

/* Prints the time in nanoseconds of a call of a script's function from the host. */
static void print_call(void (*call)(void)) { printf("call %.1f\n", median(100000, call)); }

/* Prints the time in nanoseconds of a call of the host's function from a script: what a loop that
 * calls it to add takes longer than one that adds by itself. */
static void print_callback(void (*with)(void), void (*without)(void)) {
  printf("callback %.1f\n", (median(1, with) - median(1, without)) / atof(LOOPS));
}
