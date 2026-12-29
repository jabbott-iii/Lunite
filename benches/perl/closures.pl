use strict; use warnings;
sub counter { my ($step) = @_; my $n = 0; return sub { $n = $n + $step; return $n } }
my ($one, $two) = (counter(1), counter(2));
my $last = 0;
for my $i (0 .. 1499999) { $last = $one->() + $two->() }
print "$last\n";
