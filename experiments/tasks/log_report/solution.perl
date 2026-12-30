use strict;
use warnings;

my $LINE = qr/^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d ([A-Z]+) (.+)$/;

sub log_report {
    my ($text, $top) = @_;
    my (%levels, %messages);
    my $invalid = 0;
    for my $line (split /\n/, $text) {
        next if $line eq "";
        if (my ($level, $message) = $line =~ $LINE) {
            $levels{$level}++;
            $messages{$message}++;
        } else {
            $invalid++;
        }
    }
    my @ranked = sort { $messages{$b} <=> $messages{$a} || $a cmp $b } keys %messages;
    splice @ranked, $top if @ranked > $top;
    my @top = map { [$_, $messages{$_}] } @ranked;
    return { levels => \%levels, top => \@top, invalid => $invalid };
}
