use strict;
use warnings;
use List::Util qw(all first max min);

sub read_job {
    my ($line) = @_;
    my ($head, $needs) = split /:/, $line, 2;
    my ($name, $minutes, $priority) = split " ", $head;
    return {
        name => $name,
        minutes => $minutes,
        priority => $priority // 0,
        needs => [split " ", $needs],
    };
}

sub read_jobs {
    my ($text) = @_;
    return map { read_job($_) } grep { $_ ne "" } split /\n/, $text;
}

# The jobs from `$name` to `$goal`, each followed by one that it needs.
sub path {
    my ($needs, $name, $goal, $seen) = @_;
    $seen->{$name} = 1;
    for my $other (@{$needs->{$name}}) {
        return ($name, $goal) if $other eq $goal;
        next if $seen->{$other};
        my @rest = path($needs, $other, $goal, $seen);
        return ($name, @rest) if @rest;
    }
    return;
}

sub check {
    my (@jobs) = @_;
    my %needs = map { $_->{name} => $_->{needs} } @jobs;
    for my $job (@jobs) {
        for my $name (@{$job->{needs}}) {
            die "$job->{name} needs $name, which is not a job\n" if !$needs{$name};
        }
    }
    for my $name (map { $_->{name} } @jobs) {
        my @circle = path(\%needs, $name, $name, {});
        die "circle: " . join(" > ", @circle) . "\n" if @circle;
    }
}

sub schedule {
    my ($text, $workers) = @_;
    $workers //= 1;
    my @jobs = read_jobs($text);
    check(@jobs);
    my (%ends, @plan);
    my $time = 0;
    while (@plan < @jobs) {
        my %done = map { $_ => 1 } grep { $ends{$_} <= $time } keys %ends;
        my @waiting = grep { !$ends{$_->{name}} } @jobs;
        my @ready = grep { all { $done{$_} } @{$_->{needs}} } @waiting;
        if (@ready && keys(%ends) - keys(%done) < $workers) {
            my $highest = max map { $_->{priority} } @ready;
            my $job = first { $_->{priority} == $highest } @ready;
            my $end = $time + $job->{minutes};
            $ends{$job->{name}} = $end;
            push @plan, [$job->{name}, $time, $end];
        } else {
            $time = min grep { $_ > $time } values %ends;
        }
    }
    return \@plan;
}
