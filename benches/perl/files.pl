use strict; use warnings;
use File::Temp;
my $file = File::Temp->new;
for my $i (0 .. 399999) { print $file $i * 7 % 1000, "\n" }
close $file;
my ($sum, $lines) = (0, 0);
open(my $in, "<", $file->filename) or die $!;
while (my $line = <$in>) {
    $sum = $sum + $line;
    $lines = $lines + 1;
}
close $in;
print "$lines $sum\n";
