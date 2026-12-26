import re
from collections import Counter

def top_words(text, n):
    counts = Counter(re.findall(r"[a-z]+", text.lower()))
    return sorted(counts.items(), key=lambda row: (-row[1], row[0]))[:n]

for word, count in top_words("the cat and the dog and the bird", 2):
    print(f"{word}: {count}")
