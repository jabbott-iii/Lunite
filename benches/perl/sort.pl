use strict; use warnings;
my ($seed, @records) = (42);
for my $i (0 .. 199999) {
    $seed = $seed * 16807 % 2147483647;
    push @records, {key => $seed, id => $i};
}
@records = sort { $a->{key} <=> $b->{key} } @records;
print "$records[0]{id} $records[100000]{id} $records[-1]{id}\n";
