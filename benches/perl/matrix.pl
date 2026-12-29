use strict; use warnings;
sub matrix {
    my ($n, $seed) = @_;
    my @rows;
    for my $i (0 .. $n - 1) {
        my @row;
        for my $j (0 .. $n - 1) {
            $seed = $seed * 16807 % 2147483647;
            push @row, $seed % 100;
        }
        push @rows, \@row;
    }
    return \@rows;
}
my $n = 120;
my ($x, $y) = (matrix($n, 1), matrix($n, 2));
my $trace = 0;
for my $i (0 .. $n - 1) {
    my $row = $x->[$i];
    for my $j (0 .. $n - 1) {
        my $sum = 0;
        for my $k (0 .. $n - 1) { $sum = $sum + $row->[$k] * $y->[$k][$j] }
        $trace = $trace + $sum if $i == $j;
    }
}
print "$trace\n";
