use strict;
use warnings;
use List::Util qw(all first max sum0);

sub read_fields {
    my ($line) = @_;
    my $rest = ",$line";
    my @fields;
    while ($rest =~ /,(?:"((?:[^"]|"")*)"|([^,]*))/g) {
        push @fields, defined $1 ? $1 =~ s/""/"/gr : $2;
    }
    return \@fields;
}

sub read_rows {
    my ($text) = @_;
    return map { read_fields($_) } grep { $_ ne "" } split /\n/, $text;
}

sub column_widths {
    my (@rows) = @_;
    my @columns = 0 .. $#{$rows[0]};
    return map { my $i = $_; max map { length $_->[$i] } @rows } @columns;
}

sub is_number {
    my ($field) = @_;
    return $field =~ /^-?\d+(\.\d+)?$/;
}

sub table {
    my ($text, $total) = @_;
    my @rows = read_rows($text);
    my ($header, @rest) = @rows;
    my @columns = 0 .. $#$header;
    my @right = map { my $i = $_; @rest && all { is_number($_->[$i]) } @rest } @columns;
    if (defined $total) {
        my $at = first { $header->[$_] eq $total } @columns;
        my @last = ("total", ("") x $#columns);
        $last[$at] = sprintf "%.2f", sum0(map { $_->[$at] } @rest);
        push @rows, \@last;
    }
    my @widths = column_widths(@rows);
    my $dashes = join "-+-", map { "-" x $_ } @widths;
    my @lines;
    for my $row (@rows) {
        my @cells = map { sprintf $right[$_] ? "%*s" : "%-*s", $widths[$_], $row->[$_] } @columns;
        push @lines, join(" | ", @cells) =~ s/\s+$//r;
    }
    splice @lines, 1, 0, $dashes;
    splice @lines, -1, 0, $dashes if defined $total;
    return join "\n", @lines;
}
