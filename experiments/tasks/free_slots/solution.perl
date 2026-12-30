use strict;
use warnings;

sub minutes {
    my ($time) = @_;
    my ($hours, $rest) = split /:/, $time;
    return $hours * 60 + $rest;
}

sub free_slots {
    my ($busy, $start, $stop, $length) = @_;
    my @slots;
    my $free = $start;
    my @sorted = sort { $a->[0] cmp $b->[0] } @$busy;
    for my $pair (@sorted, [$stop, $stop]) {
        my ($from, $to) = @$pair;
        $from = $stop if $from gt $stop;
        push @slots, [$free, $from] if minutes($from) - minutes($free) >= $length;
        $free = $to if $to gt $free;
    }
    return \@slots;
}
