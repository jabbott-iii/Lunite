use strict; use warnings;
my @paths = ("/", "/about", "/orders", "/orders/7", "/login");
my (%bytes, $slow);
$slow = 0;
for my $i (0 .. 149999) {
    my $line = "10.0.0." . ($i % 250) . " GET $paths[$i % 5] " . ($i % 50 == 0 ? 500 : 200) . " " . ($i % 9000) . " " . ($i % 700) . "ms";
    my ($path, $status, $size, $time) = $line =~ /^\S+ [A-Za-z]+ (\S+) (\d+) (\d+) (\d+)ms$/;
    $bytes{$path} = ($bytes{$path} || 0) + $size if $status eq "200";
    $slow = $slow + 1 if $time > 600;
}
print "$bytes{'/orders'} $bytes{'/login'} $slow\n";
