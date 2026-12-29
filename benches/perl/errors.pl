use strict; use warnings;
sub check { my ($n) = @_; die "no" if $n % 3 == 0; return $n }
my $caught = 0;
for my $i (0 .. 599999) { eval { check($i); 1 } or $caught = $caught + 1 }
print "$caught\n";
