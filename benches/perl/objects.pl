use strict; use warnings;
package P;
sub new { my ($class, $x, $y) = @_; return bless {x => $x, y => $y}, $class }
sub add { my ($self, $o) = @_; return P->new($self->{x} + $o->{x}, $self->{y} + $o->{y}) }
package main;
my $a1 = P->new(0, 0); my $d = P->new(1, 2);
for my $i (0 .. 999999) { $a1 = $a1->add($d) }
print "$a1->{x} $a1->{y}\n";
