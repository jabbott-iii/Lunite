use strict; use warnings;
my $n = 2000000;
my @s;
for my $i (0 .. $n - 1) { $s[$i] = 1 }
my $c = 0;
for my $i (2 .. $n - 1) {
    if ($s[$i]) {
        $c = $c + 1;
        for (my $j = $i * $i; $j < $n; $j += $i) { $s[$j] = 0 }
    }
}
print "$c\n";
