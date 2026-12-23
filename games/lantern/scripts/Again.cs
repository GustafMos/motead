using Mote;

/// <summary>Loads the last checkpoint from an empty scene.</summary>
public partial class Again : Node
{
    public override void _Ready() => Save.Load(Level.Slot);
}
