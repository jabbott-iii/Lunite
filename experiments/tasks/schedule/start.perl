use strict;
use warnings;
use List::Util qw(all first);

sub read_job {
    my ($line) = @_;
    my ($head, $needs) = split /:/, $line, 2;
    my ($name, $minutes) = split " ", $head;
    return { name => $name, minutes => $minutes, needs => [split " ", $needs] };
}

sub read_jobs {
    my ($text) = @_;
    return map { read_job($_) } grep { $_ ne "" } split /\n/, $text;
}

sub is_ready {
    my ($job, $done) = @_;
    return !$done->{$job->{name}} && all { $done->{$_} } @{$job->{needs}};
}

sub schedule {
    my ($text) = @_;
    my @jobs = read_jobs($text);
    my (%done, @plan);
    my $time = 0;
    while (@plan < @jobs) {
        my $job = first { is_ready($_, \%done) } @jobs;
        push @plan, [$job->{name}, $time];
        $time += $job->{minutes};
        $done{$job->{name}} = 1;
    }
    return \@plan;
}
