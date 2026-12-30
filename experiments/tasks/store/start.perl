package Store;
use strict;
use warnings;

my $REMOVED = {};

sub new {
    my ($class) = @_;
    return bless { layers => [{}] }, $class;
}

sub get {
    my ($self, $path) = @_;
    for my $layer (reverse @{$self->{layers}}) {
        next if !exists $layer->{$path};
        return ref $layer->{$path} ? undef : $layer->{$path};
    }
    return undef;
}

sub put {
    my ($self, $path, $value) = @_;
    $self->{layers}[-1]{$path} = $value;
}

sub paths {
    my ($self, $start) = @_;
    my %found = map { $_ => 1 } map { keys %$_ } @{$self->{layers}};
    return sort grep { index($_, $start) == 0 } keys %found;
}

sub remove {
    my ($self, $start) = @_;
    $self->put($_, $REMOVED) for $self->paths($start);
}

sub copy {
    my ($self, $start, $target) = @_;
    for my $path ($self->paths($start)) {
        $self->put($target . substr($path, length $start), $self->get($path));
    }
}

sub count {
    my ($self, $value) = @_;
    my $total = 0;
    for my $layer (@{$self->{layers}}) {
        $total += grep { same($_, $value) } values %$layer;
    }
    return $total;
}

sub same {
    my ($one, $other) = @_;
    return !defined $one && !defined $other if !defined $one || !defined $other;
    return $one eq $other;
}

sub begin {
    my ($self) = @_;
    push @{$self->{layers}}, {};
}

sub end {
    my ($self) = @_;
    die "no transaction\n" if @{$self->{layers}} == 1;
    return pop @{$self->{layers}};
}

sub commit {
    my ($self) = @_;
    my $changes = $self->end;
    for my $path (keys %$changes) {
        if (ref $changes->{$path}) {
            delete $self->{layers}[-1]{$path};
        } else {
            $self->put($path, $changes->{$path});
        }
    }
}

sub changes {
    my ($self) = @_;
    die "no transaction\n" if @{$self->{layers}} == 1;
    my @result;
    for my $path (sort keys %{$self->{layers}[-1]}) {
        my $before = $self->{layers}[-2]{$path};
        my $after = $self->get($path);
        push @result, [$path, $before, $after] if !same($before, $after);
    }
    return \@result;
}

package main;

sub run {
    my ($text) = @_;
    my $store = Store->new;
    my @results;
    for my $line (split /\n/, $text) {
        my ($command, @words) = split / /, $line, -1;
        if ($command eq "set") {
            $store->put($words[0], join(" ", @words[1 .. $#words]));
        } elsif ($command eq "get") {
            push @results, $store->get($words[0]);
        } elsif ($command eq "paths") {
            push @results, [$store->paths($words[0])];
        } elsif ($command eq "count") {
            push @results, $store->count(join(" ", @words));
        } elsif ($command eq "changes") {
            push @results, $store->changes;
        } elsif ($command eq "remove") {
            $store->remove($words[0]);
        } elsif ($command eq "copy") {
            $store->copy($words[0], $words[1]);
        } elsif ($command eq "begin") {
            $store->begin;
        } elsif ($command eq "commit") {
            $store->commit;
        } elsif ($command eq "rollback") {
            $store->end;
        } else {
            die "unknown command: $command\n";
        }
    }
    return \@results;
}
