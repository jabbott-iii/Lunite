use strict; use warnings;
my %t;
for my $i (0 .. 499999) { my $k = "k" . ($i % 1000); $t{$k} = ($t{$k} || 0) + 1 }
print "$t{k7}\n";
