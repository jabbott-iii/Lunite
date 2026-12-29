use strict; use warnings;
my @names = ("Ada", "Grace", "Alan", "Edsger", "Barbara");
my @rows;
for my $i (0 .. 199999) {
    push @rows, sprintf("%d,%s,%.2f,%s", $i, $names[$i % 5], $i / 8, $i % 3 == 0 ? "yes" : "no");
}
my $text = join("\n", @rows);
print length($text), " ", uc(substr($text, -20)), "\n";
