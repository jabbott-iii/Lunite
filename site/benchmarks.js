// benches/compare.py writes this file.
const BENCHMARKS = {
  "date": "2026-12-26",
  "system": "Linux x86_64",
  "rounds": 5,
  "load": [
    2.0,
    2.74,
    2.01
  ],
  "languages": {
    "Lunite": {
      "version": "80d46c5",
      "start_ms": 1.05,
      "start_kib": 4276,
      "ms": {
        "loop": 628.2,
        "fib": 697.2,
        "sieve": 1047.9,
        "words": 462.6,
        "objects": 1975.7
      },
      "fastest_ms": {
        "loop": 571.9,
        "fib": 610.8,
        "sieve": 950.8,
        "words": 457.1,
        "objects": 1813.4
      },
      "peak_kib": {
        "loop": 4216,
        "fib": 4280,
        "sieve": 53536,
        "words": 4536,
        "objects": 4216
      }
    },
    "Lua": {
      "version": "5.5.1",
      "start_ms": 0.61,
      "start_kib": 2216,
      "ms": {
        "loop": 57.8,
        "fib": 43.9,
        "sieve": 66.4,
        "words": 105.0,
        "objects": 176.0
      },
      "fastest_ms": {
        "loop": 55.4,
        "fib": 39.6,
        "sieve": 59.0,
        "words": 85.6,
        "objects": 165.6
      },
      "peak_kib": {
        "loop": 2304,
        "fib": 2224,
        "sieve": 20528,
        "words": 2356,
        "objects": 2228
      }
    },
    "Python": {
      "version": "3.12.3",
      "start_ms": 8.5,
      "start_kib": 9808,
      "ms": {
        "loop": 234.0,
        "fib": 91.1,
        "sieve": 212.2,
        "words": 106.8,
        "objects": 238.7
      },
      "fastest_ms": {
        "loop": 204.2,
        "fib": 88.7,
        "sieve": 175.2,
        "words": 94.4,
        "objects": 202.5
      },
      "peak_kib": {
        "loop": 9696,
        "fib": 9764,
        "sieve": 25516,
        "words": 9876,
        "objects": 9748
      }
    },
    "Ruby": {
      "version": "3.2.3",
      "start_ms": 41.1,
      "start_kib": 23656,
      "ms": {
        "loop": 122.3,
        "fib": 105.7,
        "sieve": 200.1,
        "words": 192.7,
        "objects": 225.1
      },
      "fastest_ms": {
        "loop": 111.5,
        "fib": 94.0,
        "sieve": 194.6,
        "words": 175.5,
        "objects": 199.2
      },
      "peak_kib": {
        "loop": 23620,
        "fib": 23660,
        "sieve": 39452,
        "words": 23744,
        "objects": 23792
      }
    },
    "Perl": {
      "version": "5.38.2",
      "start_ms": 1.44,
      "start_kib": 5104,
      "ms": {
        "loop": 272.3,
        "fib": 370.4,
        "sieve": 465.7,
        "words": 55.7,
        "objects": 684.6
      },
      "fastest_ms": {
        "loop": 257.9,
        "fib": 317.4,
        "sieve": 413.7,
        "words": 52.0,
        "objects": 601.4
      },
      "peak_kib": {
        "loop": 6096,
        "fib": 5880,
        "sieve": 71560,
        "words": 6064,
        "objects": 5944
      }
    },
    "LuaJIT": {
      "version": "2.1.1795119671",
      "start_ms": 0.74,
      "start_kib": 2372,
      "ms": {
        "loop": 11.3,
        "fib": 6.0,
        "sieve": 17.4,
        "words": 11.2,
        "objects": 2.1
      },
      "fastest_ms": {
        "loop": 10.2,
        "fib": 5.8,
        "sieve": 16.9,
        "words": 10.8,
        "objects": 2.0
      },
      "peak_kib": {
        "loop": 2496,
        "fib": 2592,
        "sieve": 18820,
        "words": 2732,
        "objects": 2484
      }
    },
    "Node.js": {
      "version": "26.13.1",
      "start_ms": 19.84,
      "start_kib": 41284,
      "ms": {
        "loop": 25.4,
        "fib": 27.4,
        "sieve": 81.2,
        "words": 63.9,
        "objects": 26.8
      },
      "fastest_ms": {
        "loop": 23.0,
        "fib": 26.3,
        "sieve": 80.8,
        "words": 58.2,
        "objects": 26.6
      },
      "peak_kib": {
        "loop": 51520,
        "fib": 51504,
        "sieve": 119708,
        "words": 54272,
        "objects": 54124
      }
    }
  }
};
