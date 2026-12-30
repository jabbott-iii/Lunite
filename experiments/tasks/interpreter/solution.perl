use strict;
use warnings;

my @LEVELS = (
    {
        "<" => sub { $_[0] < $_[1] ? 1 : 0 },
        ">" => sub { $_[0] > $_[1] ? 1 : 0 },
        "==" => sub { $_[0] == $_[1] ? 1 : 0 },
    },
    {
        "+" => sub { $_[0] + $_[1] },
        "-" => sub { $_[0] - $_[1] },
    },
    {
        "*" => sub { $_[0] * $_[1] },
        "/" => sub { ($_[0] - $_[0] % $_[1]) / $_[1] },
        "%" => sub { $_[0] % $_[1] },
    },
);

sub run {
    my ($source) = @_;
    my @lines = map { s/^\s+|\s+$//gr } split /\n/, $source;
    my (%functions, @printed);
    my @frames = ({});
    my ($call, $execute);

    my $bad = sub {
        my ($line) = @_;
        die "syntax error in line " . ($line + 1) . "\n";
    };

    my $evaluate = sub {
        my ($text, $line) = @_;
        my @tokens = $text =~ /\d+|[a-z]+|==|\S/g;
        my ($level, $value);

        my $take = sub { shift @tokens // "" };
        my $next_is = sub { @tokens && $tokens[0] eq $_[0] };

        my $arguments = sub {
            my @values;
            $take->();
            if ($next_is->(")")) {
                $take->();
                return @values;
            }
            while (1) {
                push @values, $level->(0);
                my $token = $take->();
                return @values if $token eq ")";
                $bad->($line) if $token ne ",";
            }
        };

        $value = sub {
            my $token = $take->();
            return -$value->() if $token eq "-";
            if ($token eq "(") {
                my $result = $level->(0);
                $bad->($line) if $take->() ne ")";
                return $result;
            }
            return $token + 0 if $token =~ /^\d/;
            $bad->($line) if $token !~ /^[a-z]/;
            return $call->($token, $arguments->()) if $next_is->("(");
            for my $names ($frames[-1], $frames[0]) {
                return $names->{$token} if exists $names->{$token};
            }
            die "unknown name: $token\n";
        };

        $level = sub {
            my ($n) = @_;
            return $value->() if $n == @LEVELS;
            my $left = $level->($n + 1);
            while (@tokens && $LEVELS[$n]{$tokens[0]}) {
                my $sign = $take->();
                my $right = $level->($n + 1);
                die "division by zero\n" if $sign =~ m{[/%]} && $right == 0;
                $left = $LEVELS[$n]{$sign}->($left, $right);
            }
            return $left;
        };

        my $result = $level->(0);
        $bad->($line) if @tokens;
        return $result;
    };

    $call = sub {
        my ($name, @values) = @_;
        my $function = $functions{$name} or die "unknown function: $name\n";
        my ($parameters, $start, $stop) = @$function;
        if (@values != @$parameters) {
            die "$name takes " . @$parameters . " values, not " . @values . "\n";
        }
        my %frame;
        @frame{@$parameters} = @values;
        push @frames, \%frame;
        my $result = $execute->($start, $stop);
        pop @frames;
        return $result // 0;
    };

    my $block_end = sub {
        my ($at) = @_;
        my $depth = 0;
        while ($at < @lines) {
            if ($lines[$at] =~ /^\}/) {
                return $at if $depth == 0;
                $depth--;
            }
            $depth++ if $lines[$at] =~ /\{$/;
            $at++;
        }
        die "missing }\n";
    };

    # Runs the lines before `$stop`, and returns the value of a `return` among them, or undef.
    $execute = sub {
        my ($at, $stop) = @_;
        while ($at < $stop) {
            my $line = $lines[$at];
            my $result;
            if (my ($word, $condition) = $line =~ /^(while|if)\b(.*)\{$/) {
                my $end = $block_end->($at + 1);
                if ($word eq "while") {
                    while (!defined $result && $evaluate->($condition, $at)) {
                        $result = $execute->($at + 1, $end);
                    }
                } else {
                    my $chosen = $evaluate->($condition, $at);
                    $result = $execute->($at + 1, $end) if $chosen;
                    if ($lines[$end] =~ /^\}\s*else\s*\{$/) {
                        my $start = $end + 1;
                        $end = $block_end->($start);
                        $result = $execute->($start, $end) if !$chosen;
                    }
                }
                $bad->($end) if $lines[$end] ne "}";
                $at = $end;
            } elsif (my ($name, $names) = $line =~ /^def\s+([a-z]+)\s*\(([a-z,\s]*)\)\s*\{$/) {
                my $end = $block_end->($at + 1);
                $functions{$name} = [[$names =~ /[a-z]+/g], $at + 1, $end];
                $at = $end;
            } elsif (my ($shown) = $line =~ /^print\b(.*)/) {
                push @printed, $evaluate->($shown, $at);
            } elsif (my ($given) = $line =~ /^return\b(.*)/) {
                return $evaluate->($given, $at);
            } elsif (my ($variable, $text) = $line =~ /^([a-z]+)\s*=(?!=)(.*)/) {
                $frames[-1]{$variable} = $evaluate->($text, $at);
            } elsif ($line ne "") {
                $bad->($at);
            }
            return $result if defined $result;
            $at++;
        }
        return undef;
    };

    $execute->(0, scalar @lines);
    return \@printed;
}
