use strict; use warnings;
sub build {
    my ($depth) = @_;
    return {} if $depth == 0;
    return {left => build($depth - 1), right => build($depth - 1)};
}
sub count {
    my ($tree) = @_;
    return 1 unless defined $tree->{left};
    return 1 + count($tree->{left}) + count($tree->{right});
}
my $total = 0;
for my $i (0 .. 19) { $total = $total + count(build(14)) }
print "$total\n";
