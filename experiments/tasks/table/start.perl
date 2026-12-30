use strict;
use warnings;
use List::Util qw(max);

sub read_rows {
    my ($text) = @_;
    return map { [split /,/, $_, -1] } grep { $_ ne "" } split /\n/, $text;
}

sub column_widths {
    my (@rows) = @_;
    my @columns = 0 .. $#{$rows[0]};
    return map { my $i = $_; max map { length $_->[$i] } @rows } @columns;
}

sub table {
    my ($text) = @_;
    my @rows = read_rows($text);
    my @widths = column_widths(@rows);
    my @lines;
    for my $row (@rows) {
        my @cells = map { sprintf "%-*s", $widths[$_], $row->[$_] } 0 .. $#$row;
        push @lines, join(" | ", @cells) =~ s/\s+$//r;
    }
    splice @lines, 1, 0, join("-+-", map { "-" x $_ } @widths);
    return join "\n", @lines;
}
