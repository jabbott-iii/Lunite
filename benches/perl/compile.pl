use strict; use warnings;
my @lines = ('my @t;');
for my $i (0 .. 29999) {
    push @lines, "\$t[$i] = sub { my (\$x, \$y) = \@_; return \$x * $i + \$y };";
}
push @lines, '\@t';
my $t = eval join("\n", @lines) or die $@;
print $t->[29999]->(2, 3), "\n";
