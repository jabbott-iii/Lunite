package Stock;
use strict;
use warnings;

sub new {
    my ($class) = @_;
    return bless { counts => {}, changes => [] }, $class;
}

sub change {
    my ($self, $item, $n) = @_;
    $self->{counts}{$item} += $n;
}

sub add {
    my ($self, $item, $n) = @_;
    die "bad amount: $n\n" if $n < 1;
    $self->change($item, $n);
    push @{$self->{changes}}, [$item, $n];
}

sub take {
    my ($self, $item, $n) = @_;
    die "bad amount: $n\n" if $n < 1;
    my $count = $self->count($item);
    die "only $count of $item left\n" if $count < $n;
    $self->change($item, -$n);
    push @{$self->{changes}}, [$item, -$n];
    return $self->count($item);
}

sub count {
    my ($self, $item) = @_;
    return $self->{counts}{$item} // 0;
}

sub undo {
    my ($self) = @_;
    my $change = pop @{$self->{changes}} or return 0;
    my ($item, $n) = @$change;
    $self->change($item, -$n);
    return 1;
}

sub report {
    my ($self) = @_;
    my $counts = $self->{counts};
    my @held = sort grep { $counts->{$_} > 0 } keys %$counts;
    return join "\n", map { "$_: $counts->{$_}" } @held;
}
