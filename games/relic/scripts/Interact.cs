using Mote;

/// <summary>Something the player can use with the interact key. Nodes that implement it are in the group `interact`.</summary>
public interface IInteract
{
    /// <summary>What the key does now; empty when it does nothing.</summary>
    string Prompt(Player player);
    void Use(Player player);
    /// <summary>Where the player has to be near to, and how near.</summary>
    Vector3 Spot { get; }
    float Reach { get; }
}
