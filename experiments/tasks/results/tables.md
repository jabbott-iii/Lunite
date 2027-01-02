# The tables of the test

`report.py` wrote these tables from the runs in this folder.
[The test's page](../README.md) describes the tasks, forms, models, and counts.

## The price of a session of all eight tasks, against Python

A price of 1.50 is one and a half times that of the same session in Python.

| Model | Python | Python subset | Lua 5.5 | Today's syntax | Dense | Compact | Indented | Symbols |
| :- | -: | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6 | 1.00 | 1.06 | 1.30 | 1.49 | 1.65 | 1.67 | 1.74 | 1.78 |
| Claude Haiku 5.5 | 1.00 | 1.27 | 1.73 | 2.44 | 2.60 | 2.90 | 2.62 | 2.79 |
| GPT-6.2 Sol | 1.00 | 1.09 | 1.73 | 1.31 | 1.45 | 1.20 | 1.20 | 1.63 |
| GPT-6 Luna | 1.00 | 1.29 | 2.04 | 2.90 | 2.03 | 1.84 | 2.15 | 2.14 |
| Gemini 4 Hydrogen | 1.00 | 1.00 | 1.32 | 1.55 | 1.50 | 1.49 | 1.49 | 1.56 |
| Kimi K3.1 Pro | 1.00 | 1.15 | 1.90 | 2.10 | 2.19 | — | — | — |
| MAI Code 2 | 1.00 | 0.87 | 2.17 | 2.06 | 1.77 | — | — | — |
| Median | 1.00 | 1.09 | 1.73 | 2.06 | 1.77 | 1.67 | 1.74 | 1.78 |

## The tokens for each finished task, and how many were finished

The count holds what a model read for the first time and what it wrote. The page of the form counts
in each task, and a failed task adds its tokens to those of the finished ones.

| Model | Python | Python subset | Lua 5.5 | Today's syntax | Dense | Compact | Indented | Symbols |
| :- | -: | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6 | 2,291 (16 of 16) | 2,493 (16 of 16) | 2,933 (16 of 16) | 5,094 (16 of 16) | 5,301 (16 of 16) | 5,691 (16 of 16) | 5,494 (16 of 16) | 5,681 (16 of 16) |
| Claude Haiku 5.5 | 6,983 (24 of 24) | 10,871 (24 of 24) | 16,274 (23 of 24) | 19,351 (24 of 24) | 22,921 (24 of 24) | 26,240 (24 of 24) | 25,579 (23 of 24) | 24,800 (24 of 24) |
| GPT-6.2 Sol | 1,380 (16 of 16) | 1,533 (16 of 16) | 2,537 (16 of 16) | 3,141 (16 of 16) | 3,445 (16 of 16) | 2,957 (16 of 16) | 3,032 (16 of 16) | 3,944 (16 of 16) |
| GPT-6 Luna | 2,716 (24 of 24) | 3,879 (22 of 24) | 6,451 (20 of 24) | 16,831 (13 of 24) | 9,675 (17 of 24) | 10,161 (15 of 24) | 14,430 (12 of 24) | 10,885 (16 of 24) |
| Gemini 4 Hydrogen | 9,608 (16 of 16) | 9,670 (16 of 16) | 12,792 (16 of 16) | 16,389 (16 of 16) | 15,755 (16 of 16) | 15,700 (16 of 16) | 15,746 (16 of 16) | 16,361 (16 of 16) |
| Kimi K3.1 Pro | 3,112 (16 of 16) | 3,568 (16 of 16) | 6,464 (16 of 16) | 8,198 (16 of 16) | 8,543 (16 of 16) | — | — | — |
| MAI Code 2 | 2,853 (16 of 16) | 2,458 (16 of 16) | 6,592 (16 of 16) | 7,208 (16 of 16) | 6,428 (16 of 16) | — | — | — |

## What each finished task took

The four counts of tokens are for each finished task: what a model read for the first time, read
again in a later request, showed, and only thought. The last column is the price of 1,000 finished
tasks, with the page read in each.

| Model and form | Finished | On the first try | Read | Read again | Shown | Hidden | 1,000 tasks |
| :- | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6: Python | 16 of 16 | 16 | 641 | 0 | 862 | 788 | $35.57 |
| Claude Opus 5.6: Python subset | 16 of 16 | 16 | 742 | 0 | 822 | 928 | $37.99 |
| Claude Opus 5.6: Lua 5.5 | 16 of 16 | 15 | 776 | 17 | 1,117 | 1,041 | $46.26 |
| Claude Opus 5.6: Today's syntax | 16 of 16 | 16 | 2,642 | 0 | 931 | 1,521 | $59.61 |
| Claude Opus 5.6: Dense | 16 of 16 | 16 | 2,555 | 0 | 778 | 1,968 | $65.14 |
| Claude Opus 5.6: Compact | 16 of 16 | 15 | 3,009 | 173 | 780 | 1,902 | $65.71 |
| Claude Opus 5.6: Indented | 16 of 16 | 16 | 2,593 | 0 | 745 | 2,155 | $68.38 |
| Claude Opus 5.6: Symbols | 16 of 16 | 16 | 2,708 | 0 | 800 | 2,172 | $70.28 |
| Claude Haiku 5.5: Python | 24 of 24 | 23 | 914 | 58 | 1,034 | 5,035 | $3.13 |
| Claude Haiku 5.5: Python subset | 24 of 24 | 20 | 3,663 | 172 | 1,336 | 5,872 | $3.97 |
| Claude Haiku 5.5: Lua 5.5 | 23 of 24 | 18 | 6,291 | 2,290 | 2,314 | 7,669 | $5.64 |
| Claude Haiku 5.5: Today's syntax | 24 of 24 | 22 | 4,774 | 1,322 | 1,530 | 13,047 | $7.78 |
| Claude Haiku 5.5: Dense | 24 of 24 | 15 | 8,092 | 5,546 | 2,188 | 12,641 | $8.28 |
| Claude Haiku 5.5: Compact | 24 of 24 | 17 | 9,997 | 9,147 | 2,296 | 13,947 | $9.21 |
| Claude Haiku 5.5: Indented | 23 of 24 | 16 | 10,488 | 11,667 | 2,724 | 12,367 | $8.71 |
| Claude Haiku 5.5: Symbols | 24 of 24 | 19 | 8,954 | 7,293 | 2,258 | 13,588 | $8.89 |
| GPT-6.2 Sol: Python | 16 of 16 | 16 | 478 | 0 | 569 | 333 | $9.98 |
| GPT-6.2 Sol: Python subset | 16 of 16 | 16 | 548 | 0 | 638 | 347 | $10.95 |
| GPT-6.2 Sol: Lua 5.5 | 16 of 16 | 11 | 1,013 | 165 | 1,150 | 374 | $17.28 |
| GPT-6.2 Sol: Today's syntax | 16 of 16 | 16 | 1,990 | 0 | 771 | 380 | $15.49 |
| GPT-6.2 Sol: Dense | 16 of 16 | 14 | 2,196 | 239 | 764 | 486 | $16.91 |
| GPT-6.2 Sol: Compact | 16 of 16 | 16 | 1,896 | 0 | 470 | 591 | $14.40 |
| GPT-6.2 Sol: Indented | 16 of 16 | 16 | 1,983 | 0 | 609 | 441 | $14.46 |
| GPT-6.2 Sol: Symbols | 16 of 16 | 13 | 2,565 | 394 | 895 | 483 | $18.95 |
| GPT-6 Luna: Python | 24 of 24 | 13 | 1,323 | 1,110 | 1,352 | 41 | $0.84 |
| GPT-6 Luna: Python subset | 22 of 24 | 12 | 1,942 | 2,160 | 1,909 | 28 | $1.18 |
| GPT-6 Luna: Lua 5.5 | 20 of 24 | 16 | 3,021 | 4,156 | 3,116 | 314 | $2.06 |
| GPT-6 Luna: Today's syntax | 13 of 24 | 2 | 9,746 | 18,887 | 6,779 | 306 | $4.71 |
| GPT-6 Luna: Dense | 17 of 24 | 0 | 5,956 | 11,411 | 3,521 | 198 | $2.57 |
| GPT-6 Luna: Compact | 15 of 24 | 1 | 6,378 | 13,001 | 3,554 | 229 | $2.66 |
| GPT-6 Luna: Indented | 12 of 24 | 2 | 8,858 | 17,916 | 5,348 | 224 | $3.85 |
| GPT-6 Luna: Symbols | 16 of 24 | 1 | 6,741 | 14,180 | 3,975 | 169 | $2.89 |
| Gemini 4 Hydrogen: Python | 16 of 16 | 16 | 4,706 | 4,970 | 1,369 | 3,533 | $44.20 |
| Gemini 4 Hydrogen: Python subset | 16 of 16 | 16 | 4,808 | 5,242 | 1,314 | 3,547 | $44.07 |
| Gemini 4 Hydrogen: Lua 5.5 | 16 of 16 | 14 | 6,387 | 11,145 | 1,815 | 4,590 | $58.45 |
| Gemini 4 Hydrogen: Today's syntax | 16 of 16 | 15 | 8,917 | 12,848 | 1,552 | 5,921 | $70.38 |
| Gemini 4 Hydrogen: Dense | 16 of 16 | 13 | 8,554 | 17,206 | 1,460 | 5,741 | $68.13 |
| Gemini 4 Hydrogen: Compact | 16 of 16 | 14 | 8,542 | 18,244 | 1,270 | 5,889 | $67.87 |
| Gemini 4 Hydrogen: Indented | 16 of 16 | 14 | 8,549 | 12,982 | 1,378 | 5,818 | $67.77 |
| Gemini 4 Hydrogen: Symbols | 16 of 16 | 14 | 8,892 | 19,639 | 1,575 | 5,894 | $70.83 |
| Kimi K3.1 Pro: Python | 16 of 16 | 14 | 549 | 76 | 678 | 1,885 | $26.74 |
| Kimi K3.1 Pro: Python subset | 16 of 16 | 15 | 599 | 68 | 683 | 2,286 | $30.90 |
| Kimi K3.1 Pro: Lua 5.5 | 16 of 16 | 13 | 1,768 | 1,422 | 2,069 | 2,626 | $50.78 |
| Kimi K3.1 Pro: Today's syntax | 16 of 16 | 9 | 3,006 | 1,927 | 1,760 | 3,432 | $58.32 |
| Kimi K3.1 Pro: Dense | 16 of 16 | 13 | 3,120 | 2,060 | 1,871 | 3,552 | $60.88 |
| MAI Code 2: Python | 16 of 16 | 14 | 702 | 80 | 859 | 1,292 | $5.73 |
| MAI Code 2: Python subset | 16 of 16 | 16 | 551 | 0 | 710 | 1,196 | $5.04 |
| MAI Code 2: Lua 5.5 | 16 of 16 | 9 | 2,033 | 1,484 | 2,398 | 2,162 | $12.45 |
| MAI Code 2: Today's syntax | 16 of 16 | 10 | 2,824 | 1,299 | 1,661 | 2,724 | $12.40 |
| MAI Code 2: Dense | 16 of 16 | 12 | 2,673 | 840 | 1,474 | 2,281 | $10.75 |

## How sure the prices are

The range holds 95% of 2,000 sessions drawn at random from the eight tasks. The next column counts
the tasks that cost less than in Python, with the page read in each. The others give the price in
four more ways: with the page read in each task, with the first answers alone, counted in tokens,
and in real sessions of all eight tasks.

| Model and form | Price | Range | Tasks cheaper | Page read in each task | First answers alone | In tokens | In real sessions |
| :- | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6: Python subset | 1.06 | 1.00–1.11 | 2 of 8 | 1.07 | 1.06 | 1.05 | 0.94 |
| Claude Opus 5.6: Lua 5.5 | 1.30 | 1.12–1.59 | 0 of 8 | 1.30 | 1.28 | 1.28 | 1.25 |
| Claude Opus 5.6: Today's syntax | 1.49 | 1.29–1.78 | 0 of 8 | 1.68 | 1.49 | 1.48 | 1.44 |
| Claude Opus 5.6: Dense | 1.65 | 1.49–2.06 | 0 of 8 | 1.83 | 1.65 | 1.57 | 1.52 |
| Claude Opus 5.6: Compact | 1.67 | 1.51–2.01 | 0 of 8 | 1.85 | 1.55 | 1.74 | — |
| Claude Opus 5.6: Indented | 1.74 | 1.57–2.11 | 0 of 8 | 1.92 | 1.74 | 1.64 | — |
| Claude Opus 5.6: Symbols | 1.78 | 1.59–2.25 | 0 of 8 | 1.98 | 1.78 | 1.68 | — |
| Claude Haiku 5.5: Python subset | 1.27 | 0.93–1.49 | 4 of 8 | 1.27 | 1.13 | 1.54 | 1.08 |
| Claude Haiku 5.5: Lua 5.5 | 1.73 | 1.33–2.12 | 0 of 8 | 1.73 | 1.37 | 2.23 | 1.48 |
| Claude Haiku 5.5: Today's syntax | 2.44 | 2.18–2.62 | 0 of 8 | 2.49 | 2.22 | 2.53 | 1.99 |
| Claude Haiku 5.5: Dense | 2.60 | 1.87–3.12 | 0 of 8 | 2.65 | 1.64 | 3.04 | 2.09 |
| Claude Haiku 5.5: Compact | 2.90 | 2.05–3.49 | 0 of 8 | 2.95 | 1.79 | 3.51 | — |
| Claude Haiku 5.5: Indented | 2.62 | 1.87–3.14 | 0 of 8 | 2.67 | 1.66 | 3.26 | — |
| Claude Haiku 5.5: Symbols | 2.79 | 2.07–3.30 | 0 of 8 | 2.84 | 1.77 | 3.29 | — |
| GPT-6.2 Sol: Python subset | 1.09 | 0.89–1.47 | 3 of 8 | 1.10 | 1.09 | 1.07 | 1.24 |
| GPT-6.2 Sol: Lua 5.5 | 1.73 | 1.46–2.40 | 0 of 8 | 1.73 | 1.34 | 1.84 | 1.50 |
| GPT-6.2 Sol: Today's syntax | 1.31 | 1.16–1.63 | 0 of 8 | 1.55 | 1.31 | 1.35 | 1.55 |
| GPT-6.2 Sol: Dense | 1.45 | 1.25–1.73 | 0 of 8 | 1.69 | 1.23 | 1.55 | 1.54 |
| GPT-6.2 Sol: Compact | 1.20 | 1.10–1.49 | 0 of 8 | 1.44 | 1.20 | 1.23 | — |
| GPT-6.2 Sol: Indented | 1.20 | 1.07–1.47 | 0 of 8 | 1.45 | 1.20 | 1.23 | — |
| GPT-6.2 Sol: Symbols | 1.63 | 1.26–1.89 | 0 of 8 | 1.90 | 1.26 | 1.84 | — |
| GPT-6 Luna: Python subset | 1.29 | 1.02–1.56 | 4 of 8 | 1.29 | 1.04 | 1.29 | 1.01 |
| GPT-6 Luna: Lua 5.5 | 2.04 | 1.54–2.40 | 2 of 8 | 2.04 | 1.48 | 1.98 | 2.02 |
| GPT-6 Luna: Today's syntax | 2.90 | 2.24–4.82 | 0 of 8 | 3.04 | 1.49 | 2.89 | 2.66 |
| GPT-6 Luna: Dense | 2.03 | 1.68–3.25 | 0 of 8 | 2.17 | 1.14 | 2.05 | 1.99 |
| GPT-6 Luna: Compact | 1.84 | 1.44–3.17 | 0 of 8 | 1.98 | 0.98 | 1.87 | — |
| GPT-6 Luna: Indented | 2.15 | 1.67–3.80 | 0 of 8 | 2.29 | 1.10 | 2.17 | — |
| GPT-6 Luna: Symbols | 2.14 | 1.67–3.77 | 0 of 8 | 2.29 | 1.10 | 2.16 | — |
| Gemini 4 Hydrogen: Python subset | 1.00 | 0.91–1.14 | 3 of 8 | 1.00 | — | 1.00 | — |
| Gemini 4 Hydrogen: Lua 5.5 | 1.32 | 1.25–1.44 | 0 of 8 | 1.32 | — | 1.33 | — |
| Gemini 4 Hydrogen: Today's syntax | 1.55 | 1.42–1.77 | 0 of 8 | 1.59 | — | 1.57 | — |
| Gemini 4 Hydrogen: Dense | 1.50 | 1.31–1.82 | 0 of 8 | 1.54 | — | 1.50 | — |
| Gemini 4 Hydrogen: Compact | 1.49 | 1.28–1.91 | 0 of 8 | 1.54 | — | 1.50 | — |
| Gemini 4 Hydrogen: Indented | 1.49 | 1.29–1.87 | 0 of 8 | 1.53 | — | 1.50 | — |
| Gemini 4 Hydrogen: Symbols | 1.56 | 1.38–1.87 | 0 of 8 | 1.60 | — | 1.55 | — |
| Kimi K3.1 Pro: Python subset | 1.15 | 1.10–1.27 | 0 of 8 | 1.16 | 1.17 | 1.13 | — |
| Kimi K3.1 Pro: Lua 5.5 | 1.90 | 1.18–2.45 | 1 of 8 | 1.90 | 1.34 | 2.08 | — |
| Kimi K3.1 Pro: Today's syntax | 2.10 | 1.68–2.40 | 0 of 8 | 2.18 | 1.62 | 2.24 | — |
| Kimi K3.1 Pro: Dense | 2.19 | 1.45–2.79 | 0 of 8 | 2.28 | 1.61 | 2.34 | — |
| MAI Code 2: Python subset | 0.87 | 0.81–1.05 | 4 of 8 | 0.88 | 0.99 | 0.84 | — |
| MAI Code 2: Lua 5.5 | 2.17 | 1.54–2.60 | 0 of 8 | 2.17 | 1.47 | 2.31 | — |
| MAI Code 2: Today's syntax | 2.06 | 1.65–2.41 | 0 of 8 | 2.16 | 1.69 | 2.08 | — |
| MAI Code 2: Dense | 1.77 | 1.25–2.21 | 0 of 8 | 1.87 | 1.49 | 1.80 | — |

## Where the difference comes from

How much more or less a session costs for what a model read, showed, and only thought, as a share of
its price in Python.

| Model and form | Read | Shown | Hidden | In all |
| :- | -: | -: | -: | -: |
| Claude Opus 5.6: Python subset | +0% | -2% | +8% | +6% |
| Claude Opus 5.6: Lua 5.5 | +2% | +14% | +14% | +30% |
| Claude Opus 5.6: Today's syntax | +4% | +4% | +41% | +49% |
| Claude Opus 5.6: Dense | +3% | -5% | +66% | +65% |
| Claude Opus 5.6: Compact | +9% | -5% | +63% | +67% |
| Claude Opus 5.6: Indented | +3% | -7% | +77% | +74% |
| Claude Opus 5.6: Symbols | +4% | -3% | +78% | +78% |
| Claude Haiku 5.5: Python subset | +9% | +5% | +13% | +27% |
| Claude Haiku 5.5: Lua 5.5 | +17% | +19% | +37% | +73% |
| Claude Haiku 5.5: Today's syntax | +8% | +8% | +128% | +144% |
| Claude Haiku 5.5: Dense | +20% | +18% | +122% | +160% |
| Claude Haiku 5.5: Compact | +27% | +20% | +143% | +190% |
| Claude Haiku 5.5: Indented | +28% | +25% | +109% | +162% |
| Claude Haiku 5.5: Symbols | +23% | +20% | +137% | +179% |
| GPT-6.2 Sol: Python subset | +0% | +7% | +1% | +9% |
| GPT-6.2 Sol: Lua 5.5 | +11% | +58% | +4% | +73% |
| GPT-6.2 Sol: Today's syntax | +6% | +20% | +5% | +31% |
| GPT-6.2 Sol: Dense | +10% | +20% | +15% | +45% |
| GPT-6.2 Sol: Compact | +4% | -10% | +26% | +20% |
| GPT-6.2 Sol: Indented | +5% | +4% | +11% | +20% |
| GPT-6.2 Sol: Symbols | +16% | +33% | +15% | +63% |
| GPT-6 Luna: Python subset | +6% | +24% | -1% | +29% |
| GPT-6 Luna: Lua 5.5 | +17% | +74% | +13% | +104% |
| GPT-6 Luna: Today's syntax | +44% | +138% | +7% | +190% |
| GPT-6 Luna: Dense | +29% | +68% | +6% | +103% |
| GPT-6 Luna: Compact | +27% | +52% | +6% | +84% |
| GPT-6 Luna: Indented | +32% | +79% | +4% | +115% |
| GPT-6 Luna: Symbols | +33% | +77% | +4% | +114% |
| Gemini 4 Hydrogen: Python subset | +0% | -1% | +0% | -0% |
| Gemini 4 Hydrogen: Lua 5.5 | +7% | +8% | +18% | +32% |
| Gemini 4 Hydrogen: Today's syntax | +11% | +3% | +41% | +55% |
| Gemini 4 Hydrogen: Dense | +11% | +2% | +37% | +50% |
| Gemini 4 Hydrogen: Compact | +11% | -2% | +40% | +49% |
| Gemini 4 Hydrogen: Indented | +10% | +0% | +39% | +49% |
| Gemini 4 Hydrogen: Symbols | +12% | +4% | +40% | +56% |
| Kimi K3.1 Pro: Python subset | -0% | +0% | +15% | +15% |
| Kimi K3.1 Pro: Lua 5.5 | +10% | +52% | +28% | +90% |
| Kimi K3.1 Pro: Today's syntax | +11% | +40% | +58% | +110% |
| Kimi K3.1 Pro: Dense | +12% | +45% | +62% | +119% |
| MAI Code 2: Python subset | -2% | -6% | -4% | -13% |
| MAI Code 2: Lua 5.5 | +12% | +67% | +38% | +117% |
| MAI Code 2: Today's syntax | +8% | +35% | +62% | +106% |
| MAI Code 2: Dense | +7% | +27% | +43% | +77% |

## Real sessions of eight tasks

The means of the sessions in which a model did all eight tasks in one conversation. The tries are
for each task.

| Model and form | Sessions | Finished | Tries | Shown | Hidden | Price |
| :- | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6: Python | 2 | 16 of 16 | 1.00 | 6,771 | 5,180 | $0.3041 |
| Claude Opus 5.6: Python subset | 2 | 16 of 16 | 1.00 | 6,399 | 4,756 | $0.2856 |
| Claude Opus 5.6: Lua 5.5 | 2 | 16 of 16 | 1.00 | 8,700 | 6,330 | $0.3809 |
| Claude Opus 5.6: Today's syntax | 2 | 16 of 16 | 1.00 | 7,474 | 9,549 | $0.4386 |
| Claude Opus 5.6: Dense | 2 | 16 of 16 | 1.00 | 6,942 | 11,282 | $0.4622 |
| Claude Haiku 5.5: Python | 3 | 24 of 24 | 1.00 | 7,652 | 32,508 | $0.0251 |
| Claude Haiku 5.5: Python subset | 3 | 24 of 24 | 1.04 | 7,777 | 34,992 | $0.0270 |
| Claude Haiku 5.5: Lua 5.5 | 3 | 24 of 24 | 1.17 | 13,166 | 45,326 | $0.0371 |
| Claude Haiku 5.5: Today's syntax | 3 | 24 of 24 | 1.08 | 11,108 | 67,516 | $0.0499 |
| Claude Haiku 5.5: Dense | 3 | 24 of 24 | 1.17 | 13,952 | 67,640 | $0.0525 |
| GPT-6.2 Sol: Python | 2 | 16 of 16 | 1.00 | 4,339 | 1,414 | $0.0767 |
| GPT-6.2 Sol: Python subset | 2 | 16 of 16 | 1.00 | 4,850 | 2,216 | $0.0949 |
| GPT-6.2 Sol: Lua 5.5 | 2 | 16 of 16 | 1.00 | 6,627 | 2,259 | $0.1153 |
| GPT-6.2 Sol: Today's syntax | 2 | 16 of 16 | 1.00 | 6,072 | 2,828 | $0.1186 |
| GPT-6.2 Sol: Dense | 2 | 16 of 16 | 1.12 | 5,838 | 3,011 | $0.1185 |
| GPT-6 Luna: Python | 3 | 23 of 24 | 1.62 | 10,206 | 1,271 | $0.0080 |
| GPT-6 Luna: Python subset | 3 | 23 of 24 | 1.79 | 10,972 | 470 | $0.0081 |
| GPT-6 Luna: Lua 5.5 | 3 | 20 of 24 | 2.21 | 21,977 | 977 | $0.0162 |
| GPT-6 Luna: Today's syntax | 3 | 15 of 24 | 3.17 | 25,341 | 2,861 | $0.0213 |
| GPT-6 Luna: Dense | 3 | 17 of 24 | 3.00 | 19,452 | 1,241 | $0.0159 |

## The dense form against Python, at two efforts

The first two columns give the price of a session against Python at each effort. The next four give
the hidden tokens for each task.

| Model | Medium | Low | Hidden: Python | at low | Hidden: Dense | at low | Finished at low: Python | Dense |
| :- | -: | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6 | 1.65 | 1.76 | 788 | 694 | 1,968 | 1,876 | 16 of 16 | 16 of 16 |
| Claude Haiku 5.5 | 2.60 | 2.77 | 5,035 | 4,058 | 12,641 | 10,185 | 16 of 16 | 16 of 16 |
| GPT-6.2 Sol | 1.45 | 1.28 | 333 | 53 | 486 | 57 | 16 of 16 | 16 of 16 |

## The length of the first answers

The tokens of the first answers to all eight tasks together, as each model counts them. The length
against Python is in parentheses. Gemini's requests can't be split by answer.

| Form | Claude Opus 5.6 | Claude Haiku 5.5 | GPT-6.2 Sol | GPT-6 Luna | Gemini 4 Hydrogen | Kimi K3.1 Pro | MAI Code 2 |
| :- | -: | -: | -: | -: | -: | -: | -: |
| Python | 6,894 (1.00) | 7,885 (1.00) | 4,551 (1.00) | 4,847 (1.00) | — | 4,990 (1.00) | 5,252 (1.00) |
| Python subset | 6,580 (0.95) | 7,711 (0.98) | 5,108 (1.12) | 5,010 (1.03) | — | 5,142 (1.03) | 5,682 (1.08) |
| Lua 5.5 | 8,706 (1.26) | 10,433 (1.32) | 6,852 (1.51) | 7,106 (1.47) | — | 7,290 (1.46) | 8,450 (1.61) |
| Today's syntax | 7,447 (1.08) | 9,184 (1.16) | 6,168 (1.36) | 6,864 (1.42) | — | 6,483 (1.30) | 7,122 (1.36) |
| Dense | 6,222 (0.90) | 7,636 (0.97) | 4,918 (1.08) | 4,903 (1.01) | — | 5,816 (1.17) | 6,385 (1.22) |
| Compact | 5,311 (0.77) | 6,876 (0.87) | 3,760 (0.83) | 4,218 (0.87) | — | — | — |
| Indented | 5,962 (0.86) | 7,616 (0.97) | 4,872 (1.07) | 4,841 (1.00) | — | — | — |
| Symbols | 6,400 (0.93) | 7,582 (0.96) | 5,105 (1.12) | 4,832 (1.00) | — | — | — |

## The length of each page

The tokens that the page of a form adds to a request in Python, as each model counts them.

| Form | Claude Opus 5.6 | Claude Haiku 5.5 | GPT-6.2 Sol | GPT-6 Luna | Gemini 4 Hydrogen | Kimi K3.1 Pro | MAI Code 2 |
| :- | -: | -: | -: | -: | -: | -: | -: |
| Python subset | 101 | 101 | 70 | 70 | 72 | 70 | 70 |
| Today's syntax | 1,938 | 1,938 | 1,456 | 1,456 | 1,504 | 1,419 | 1,456 |
| Dense | 1,936 | 1,936 | 1,485 | 1,485 | 1,522 | 1,448 | 1,486 |
| Compact | 1,944 | 1,944 | 1,446 | 1,446 | 1,505 | — | — |
| Indented | 1,976 | 1,976 | 1,518 | 1,518 | 1,550 | — | — |
| Symbols | 2,088 | 2,088 | 1,602 | 1,602 | 1,632 | — | — |

## The size of each task

The mean tokens of the first answers in Python, as each model counts them.

| Task | Claude Opus 5.6 | Claude Haiku 5.5 | GPT-6.2 Sol | GPT-6 Luna | Gemini 4 Hydrogen | Kimi K3.1 Pro | MAI Code 2 |
| :- | -: | -: | -: | -: | -: | -: | -: |
| `free_slots` | 365 | 366 | 213 | 265 | — | 252 | 270 |
| `interpreter` | 2,868 | 3,508 | 1,682 | 1,792 | — | 2,250 | 2,210 |
| `log_report` | 508 | 490 | 279 | 237 | — | 268 | 288 |
| `paragraphs` | 211 | 237 | 173 | 179 | — | 158 | 194 |
| `schedule` | 848 | 945 | 791 | 727 | — | 716 | 908 |
| `stock` | 510 | 498 | 307 | 332 | — | 326 | 320 |
| `store` | 966 | 1,004 | 714 | 704 | — | 633 | 654 |
| `table` | 618 | 838 | 391 | 611 | — | 388 | 408 |

## How many tries failed

A model had at most five tries for each task.

| Model | Python | Python subset | Lua 5.5 | Today's syntax | Dense | Compact | Indented | Symbols |
| :- | -: | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6 | 0 of 16 | 0 of 16 | 1 of 17 | 0 of 16 | 0 of 16 | 1 of 17 | 0 of 16 | 0 of 16 |
| Claude Haiku 5.5 | 1 of 25 | 4 of 28 | 10 of 33 | 3 of 27 | 13 of 37 | 14 of 38 | 16 of 39 | 12 of 36 |
| GPT-6.2 Sol | 0 of 16 | 0 of 16 | 5 of 21 | 0 of 16 | 2 of 18 | 0 of 16 | 0 of 16 | 3 of 19 |
| GPT-6 Luna | 16 of 40 | 24 of 46 | 28 of 48 | 81 of 94 | 73 of 90 | 75 of 90 | 82 of 94 | 81 of 97 |
| Gemini 4 Hydrogen | 0 of 16 | 0 of 16 | 2 of 18 | 1 of 17 | 3 of 19 | 3 of 19 | 2 of 18 | 4 of 20 |
| Kimi K3.1 Pro | 2 of 18 | 1 of 17 | 7 of 23 | 10 of 26 | 7 of 23 | — | — | — |
| MAI Code 2 | 2 of 18 | 0 of 16 | 11 of 27 | 8 of 24 | 5 of 21 | — | — | — |

## What the failed tries did wrong

Each failed try counts once, under the error that stopped it.

| What was wrong | Python | Python subset | Lua 5.5 | Today's syntax | Dense forms |
| :- | -: | -: | -: | -: | -: |
| A `{` in a string, which starts a field | 0 | 0 | 0 | 0 | 49 |
| A type used like a class of Python | 0 | 0 | 0 | 0 | 56 |
| A function with too many parameters, as for `sort` | 0 | 0 | 0 | 0 | 28 |
| `max`, `min`, or `sum` called as a function | 0 | 0 | 0 | 0 | 20 |
| `f"…"` | 0 | 0 | 0 | 0 | 17 |
| A module that isn't there | 0 | 2 | 0 | 0 | 12 |
| Another name, field, or method that isn't there | 0 | 1 | 0 | 7 | 14 |
| Other wrong arguments | 0 | 0 | 0 | 0 | 5 |
| Other syntax that the language lacks | 1 | 2 | 13 | 19 | 67 |
| Another error | 9 | 11 | 9 | 40 | 21 |
| A wrong result | 11 | 13 | 42 | 37 | 101 |
| No end within 5 s | 0 | 0 | 0 | 0 | 6 |
| All tries, passed ones included | 149 | 155 | 187 | 220 | 775 |

## Habits in the first answers in the dense forms

How many first answers hold a form that models know from other languages. The dense syntax refuses
each one but the last.

| Habit | Claude Opus 5.6 | Claude Haiku 5.5 | GPT-6.2 Sol | GPT-6 Luna | Gemini 4 Hydrogen | Kimi K3.1 Pro | MAI Code 2 |
| :- | -: | -: | -: | -: | -: | -: | -: |
| `f"…"` | 0 | 11 | 0 | 4 | 0 | 0 | 0 |
| `def` | 0 | 12 | 0 | 6 | 0 | 0 | 0 |
| Named arguments | 0 | 3 | 0 | 2 | 0 | 0 | 0 |
| `{a, b}` as a map | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| `len(x)` | 0 | 12 | 0 | 5 | 0 | 0 | 0 |
| `max(…)`, `min(…)`, or `sum(…)` | 0 | 12 | 0 | 18 | 0 | 0 | 0 |
| `None`, `True`, or `False` | 0 | 12 | 0 | 5 | 0 | 0 | 0 |
| `import` | 0 | 11 | 0 | 5 | 0 | 0 | 0 |
| `"-" * n` | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| `self.x`, which is allowed | 2 | 24 | 1 | 14 | 4 | 0 | 0 |
| Answers | 64 | 96 | 64 | 96 | 64 | 16 | 16 |

## How often the models were right in each language

The share of answers that passed every hidden check of their task: the first answer, and one of at
most five. It is the mean of the seven models, each of which counts as much as another. The range
holds 95% of 2,000 tests of eight tasks, drawn at random from the eight with repeats. The prices are
those of a session of all eight tasks, against Python and against today's syntax of Lunite, each the
median of the models. mlua runs Lua 5.5, so that row stands for it too.

| Language | On the first try | Range | Within five tries | Range | Price of a session | Price against today's Lunite | Runs |
| :- | -: | -: | -: | -: | -: | -: | -: |
| Python | 89% | 85–94% | 100% | 100–100% | 1.00 | 0.49 | 128 |
| JavaScript | 94% | 87–100% | 99% | 98–100% | 1.15 | 0.56 | 128 |
| Ruby | 87% | 80–94% | 99% | 98–100% | 1.06 | 0.62 | 128 |
| Perl | 83% | 77–87% | 99% | 98–100% | 1.46 | 0.79 | 128 |
| Lua 5.5 | 76% | 58–90% | 97% | 94–99% | 1.73 | 0.87 | 128 |
| LuaJIT | 85% | 68–98% | 97% | 94–99% | 1.62 | 0.88 | 128 |
| Monty | 91% | 84–97% | 99% | 96–100% | 1.16 | 0.57 | 128 |
| Rhai | 82% | 72–91% | 95% | 92–99% | 2.06 | 1.06 | 128 |
| Today's syntax | 73% | 65–81% | 93% | 90–97% | 2.06 | 1.00 | 128 |
| Dense | 70% | 55–81% | 96% | 92–99% | 1.77 | 1.04 | 128 |

## How often they were right in Lunite, against each other language

How many more or fewer answers were right in today's syntax, in points of a percentage, with a range
drawn in the same way. A range that holds 0 means that the test can't tell the two apart.

| Lunite today, against | On the first try | Range | Within five tries | Range |
| :- | -: | -: | -: | -: |
| Python | -16 points | -24 to -9 | -7 points | -10 to -3 |
| JavaScript | -21 points | -27 to -15 | -6 points | -10 to -3 |
| Ruby | -14 points | -20 to -8 | -6 points | -10 to -3 |
| Perl | -10 points | -16 to -4 | -5 points | -8 to -2 |
| Lua 5.5 | -2 points | -11 to +9 | -4 points | -7 to -1 |
| LuaJIT | -12 points | -22 to -1 | -4 points | -7 to +0 |
| Monty | -18 points | -23 to -13 | -5 points | -9 to -2 |
| Rhai | -9 points | -17 to -1 | -2 points | -6 to +1 |
| Dense | +4 points | -7 to +14 | -2 points | -7 to +2 |

## The four languages for a Rust program, pair by pair

How many more or fewer answers were right in the first language of a pair than in the other, in
points of a percentage, with a range drawn in the same way.

| Language | Against | On the first try | Range | Within five tries | Range |
| :- | -: | -: | -: | -: | -: |
| Lunite today | Monty | -18 points | -23 to -13 | -5 points | -9 to -2 |
| Lunite today | Rhai | -9 points | -17 to -1 | -2 points | -6 to +1 |
| Lunite today | mlua (Lua 5.5) | -2 points | -11 to +9 | -4 points | -7 to -1 |
| Monty | Rhai | +9 points | +1 to +16 | +4 points | +1 to +7 |
| Monty | mlua (Lua 5.5) | +15 points | +4 to +29 | +2 points | +0 to +4 |
| Rhai | mlua (Lua 5.5) | +6 points | -4 to +17 | -2 points | -5 to +1 |

## How sure the order of the languages is

Each language against the one that comes after it, when the one that was most often right on the
first try comes first. The range is drawn in the same way.

| Language | Against the next one | On the first try | Range |
| :- | -: | -: | -: |
| JavaScript | Monty | +3 points | -1 to +9 |
| Monty | Python | +1 points | -5 to +7 |
| Python | Ruby | +2 points | -4 to +9 |
| Ruby | LuaJIT | +1 points | -7 to +14 |
| LuaJIT | Perl | +2 points | -10 to +12 |
| Perl | Rhai | +1 points | -6 to +8 |
| Rhai | Lua 5.5 | +6 points | -4 to +17 |
| Lua 5.5 | Today's syntax | +2 points | -9 to +11 |
| Today's syntax | Dense | +4 points | -7 to +14 |

## Right on the first try, by model

How many runs had a right first answer.

| Model | Python | JavaScript | Ruby | Perl | Lua 5.5 | LuaJIT | Monty | Rhai | Today's syntax | Dense |
| :- | -: | -: | -: | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 15 of 16 | 16 of 16 | 16 of 16 | 13 of 16 | 16 of 16 | 16 of 16 |
| Claude Haiku 5.5 | 23 of 24 | 23 of 24 | 24 of 24 | 23 of 24 | 18 of 24 | 20 of 24 | 24 of 24 | 21 of 24 | 22 of 24 | 15 of 24 |
| GPT-6.2 Sol | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 11 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 14 of 16 |
| GPT-6 Luna | 13 of 24 | 19 of 24 | 11 of 24 | 4 of 24 | 16 of 24 | 14 of 24 | 13 of 24 | 10 of 24 | 2 of 24 | 0 of 24 |
| Gemini 4 Hydrogen | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 14 of 16 | 14 of 16 | 16 of 16 | 15 of 16 | 15 of 16 | 13 of 16 |
| Kimi K3.1 Pro | 14 of 16 | 15 of 16 | 15 of 16 | 14 of 16 | 13 of 16 | 14 of 16 | 14 of 16 | 13 of 16 | 9 of 16 | 13 of 16 |
| MAI Code 2 | 14 of 16 | 14 of 16 | 11 of 16 | 13 of 16 | 9 of 16 | 13 of 16 | 15 of 16 | 14 of 16 | 10 of 16 | 12 of 16 |

## Right within five tries, by model

How many runs ended with a right answer.

| Model | Python | JavaScript | Ruby | Perl | Lua 5.5 | LuaJIT | Monty | Rhai | Today's syntax | Dense |
| :- | -: | -: | -: | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 |
| Claude Haiku 5.5 | 24 of 24 | 24 of 24 | 24 of 24 | 24 of 24 | 23 of 24 | 24 of 24 | 24 of 24 | 24 of 24 | 24 of 24 | 24 of 24 |
| GPT-6.2 Sol | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 |
| GPT-6 Luna | 24 of 24 | 23 of 24 | 23 of 24 | 22 of 24 | 20 of 24 | 19 of 24 | 22 of 24 | 16 of 24 | 13 of 24 | 17 of 24 |
| Gemini 4 Hydrogen | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 |
| Kimi K3.1 Pro | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 |
| MAI Code 2 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 |

## Right on the first try, by task

The same runs, by task.

| Task | Python | JavaScript | Ruby | Perl | Lua 5.5 | LuaJIT | Monty | Rhai | Today's syntax | Dense |
| :- | -: | -: | -: | -: | -: | -: | -: | -: | -: | -: |
| `log_report` | 15 of 16 | 16 of 16 | 15 of 16 | 13 of 16 | 12 of 16 | 16 of 16 | 16 of 16 | 15 of 16 | 10 of 16 | 9 of 16 |
| `free_slots` | 16 of 16 | 16 of 16 | 16 of 16 | 13 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 13 of 16 | 13 of 16 | 11 of 16 |
| `stock` | 14 of 16 | 16 of 16 | 14 of 16 | 13 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 16 of 16 | 13 of 16 | 13 of 16 |
| `interpreter` | 12 of 16 | 12 of 16 | 11 of 16 | 10 of 16 | 3 of 16 | 4 of 16 | 12 of 16 | 8 of 16 | 8 of 16 | 3 of 16 |
| `table` | 15 of 16 | 11 of 16 | 12 of 16 | 12 of 16 | 8 of 16 | 11 of 16 | 12 of 16 | 11 of 16 | 10 of 16 | 12 of 16 |
| `schedule` | 14 of 16 | 16 of 16 | 13 of 16 | 13 of 16 | 14 of 16 | 15 of 16 | 16 of 16 | 14 of 16 | 13 of 16 | 10 of 16 |
| `paragraphs` | 13 of 16 | 16 of 16 | 16 of 16 | 14 of 16 | 14 of 16 | 16 of 16 | 14 of 16 | 11 of 16 | 13 of 16 | 13 of 16 |
| `store` | 13 of 16 | 16 of 16 | 12 of 16 | 14 of 16 | 13 of 16 | 13 of 16 | 12 of 16 | 14 of 16 | 10 of 16 | 12 of 16 |

## How the first tries failed

What stopped the first answer, in each language.

| First try | Python | JavaScript | Ruby | Perl | Lua 5.5 | LuaJIT | Monty | Rhai | Today's syntax | Dense |
| :- | -: | -: | -: | -: | -: | -: | -: | -: | -: | -: |
| Right | 112 | 119 | 109 | 102 | 96 | 107 | 114 | 102 | 90 | 83 |
| The program doesn't start | 1 | 0 | 1 | 5 | 11 | 1 | 0 | 9 | 12 | 30 |
| An error in a check | 6 | 2 | 9 | 5 | 4 | 3 | 6 | 3 | 14 | 8 |
| A wrong result | 9 | 6 | 9 | 16 | 17 | 17 | 8 | 14 | 12 | 7 |
| No end within 5 s | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |

## The same runs on two days

The models did Python, Lua, and both syntaxes of Lunite on December 27, 2026, Monty and Rhai on
January 1, 2027, and the other languages on December 29, 2026. That day, they also did some of the
first ones again. The columns compare the models that did a language on both days.

| Language | First try, December 27 | December 29 | Within five, December 27 | December 29 | Runs |
| :- | -: | -: | -: | -: | -: |
| Python | 89% | 95% | 100% | 100% | 128 and 56 |
| Lua 5.5 | 75% | 75% | 97% | 96% | 112 and 48 |
| Today's syntax | 76% | 71% | 92% | 90% | 112 and 48 |

## The price of a session of all eight tasks, against Python, in each language

A price of 1.50 is one and a half times that of the same session in Python.

| Model | Python | JavaScript | Ruby | Perl | Lua 5.5 | LuaJIT | Monty | Rhai | Today's syntax | Dense |
| :- | -: | -: | -: | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6 | 1.00 | 1.25 | 0.93 | 1.46 | 1.30 | 1.43 | 1.12 | 1.90 | 1.49 | 1.65 |
| Claude Haiku 5.5 | 1.00 | 1.07 | 1.06 | 1.40 | 1.73 | 1.62 | 1.08 | 3.10 | 2.44 | 2.60 |
| GPT-6.2 Sol | 1.00 | 1.17 | 1.00 | 1.28 | 1.73 | 1.39 | 1.16 | 1.79 | 1.31 | 1.45 |
| GPT-6 Luna | 1.00 | 0.92 | 1.15 | 1.86 | 2.04 | 2.28 | 1.30 | 2.44 | 2.90 | 2.03 |
| Gemini 4 Hydrogen | 1.00 | 1.05 | 1.03 | 1.23 | 1.32 | 1.34 | 1.18 | 1.64 | 1.55 | 1.50 |
| Kimi K3.1 Pro | 1.00 | 1.16 | 1.37 | 1.66 | 1.90 | 1.85 | 1.20 | 2.07 | 2.10 | 2.19 |
| MAI Code 2 | 1.00 | 1.15 | 1.28 | 1.56 | 2.17 | 2.04 | 1.14 | 2.06 | 2.06 | 1.77 |
| Median | 1.00 | 1.15 | 1.06 | 1.46 | 1.73 | 1.62 | 1.16 | 2.06 | 2.06 | 1.77 |

## The tokens for each finished task, and how many were finished, in each language

The count holds what a model read for the first time and what it wrote. The page of the form counts
in each task, and a failed task adds its tokens to those of the finished ones.

| Model | Python | JavaScript | Ruby | Perl | Lua 5.5 | LuaJIT | Monty | Rhai | Today's syntax | Dense |
| :- | -: | -: | -: | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6 | 2,291 (16 of 16) | 2,773 (16 of 16) | 2,158 (16 of 16) | 3,200 (16 of 16) | 2,933 (16 of 16) | 3,135 (16 of 16) | 3,022 (16 of 16) | 5,992 (16 of 16) | 5,094 (16 of 16) | 5,301 (16 of 16) |
| Claude Haiku 5.5 | 6,983 (24 of 24) | 7,450 (24 of 24) | 7,124 (24 of 24) | 9,760 (24 of 24) | 16,274 (23 of 24) | 14,263 (24 of 24) | 7,780 (24 of 24) | 25,006 (24 of 24) | 19,351 (24 of 24) | 22,921 (24 of 24) |
| GPT-6.2 Sol | 1,380 (16 of 16) | 1,569 (16 of 16) | 1,378 (16 of 16) | 2,004 (16 of 16) | 2,537 (16 of 16) | 1,836 (16 of 16) | 1,904 (16 of 16) | 4,371 (16 of 16) | 3,141 (16 of 16) | 3,445 (16 of 16) |
| GPT-6 Luna | 2,716 (24 of 24) | 2,543 (23 of 24) | 3,271 (23 of 24) | 5,436 (22 of 24) | 6,451 (20 of 24) | 7,705 (19 of 24) | 4,226 (22 of 24) | 11,740 (16 of 24) | 16,831 (13 of 24) | 9,675 (17 of 24) |
| Gemini 4 Hydrogen | 9,608 (16 of 16) | 10,190 (16 of 16) | 9,867 (16 of 16) | 11,871 (16 of 16) | 12,792 (16 of 16) | 12,944 (16 of 16) | 11,817 (16 of 16) | 17,357 (16 of 16) | 16,389 (16 of 16) | 15,755 (16 of 16) |
| Kimi K3.1 Pro | 3,112 (16 of 16) | 3,535 (16 of 16) | 4,295 (16 of 16) | 4,952 (16 of 16) | 6,464 (16 of 16) | 5,940 (16 of 16) | 4,033 (16 of 16) | 7,616 (16 of 16) | 8,198 (16 of 16) | 8,543 (16 of 16) |
| MAI Code 2 | 2,853 (16 of 16) | 3,310 (16 of 16) | 3,623 (16 of 16) | 4,421 (16 of 16) | 6,592 (16 of 16) | 6,123 (16 of 16) | 3,509 (16 of 16) | 7,076 (16 of 16) | 7,208 (16 of 16) | 6,428 (16 of 16) |

